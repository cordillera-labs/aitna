//! `compile::joint_rests` gives the joint rests of N param values. One compile
//! serves them all where `dof_reach::dof_only` permits it, and the result must be
//! the one that N compiles give, bit for bit.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

use aitna_core::ast::{Stmt, StmtKind};
use aitna_core::compile::{compile_static_with_params, joint_rests, Params};
use aitna_core::dof_reach::{dof_only, joints_only, parts_only, Blocker, Slim};
use aitna_core::exactnum::Num;
use aitna_core::modules::Resolver;
use aitna_core::timings::{collect, native_clock, Stage};

struct Asset<'a> {
    shape: &'a str,
    body: &'a [Stmt],
    src: &'a str,
    prog: &'a [Stmt],
    dir: Option<&'a Path>,
    params: Params,
    /// The files of a slim shape. `None` reads the disk.
    resolver: Option<&'a Resolver>,
}

type Rests = Result<Vec<BTreeMap<String, u64>>, String>;

impl Asset<'_> {
    /// One compile per value: the definition of the right answer.
    fn full(&self, param: &str, values: &[Num]) -> Rests {
        let one = |v: &Num| {
            let mut b = self.params.clone();
            b.insert(param.to_string(), v.clone());
            let disk = Resolver::default();
            let r = self.resolver.unwrap_or(&disk);
            let ir = compile_static_with_params(self.shape, self.body, self.src, None, &b, self.prog, self.dir, r)?;
            Ok(ir.joints.iter().map(|j| (j.id.clone(), j.rest.to_bits())).collect())
        };
        values.iter().map(one).collect()
    }

    /// The function under test, and the number of compiles that it ran.
    fn sampled(&self, param: &str, values: &[Num]) -> (Rests, u32) {
        let disk = Resolver::default();
        let r = self.resolver.unwrap_or(&disk);
        let (out, t) = collect(native_clock, || {
            joint_rests(self.shape, self.body, self.src, None, &self.params, self.prog, self.dir, r, param, values)
        });
        let bits = |m: HashMap<String, f64>| m.into_iter().map(|(k, v)| (k, v.to_bits())).collect();
        (out.map(|v| v.into_iter().map(bits).collect()), t.stage_calls(Stage::Evaluate))
    }
}

fn shape_of<'a>(prog: &'a [Stmt], want: &str) -> &'a [Stmt] {
    prog.iter()
        .find_map(|st| match &st.kind {
            StmtKind::Shape { name, body } if name == want => Some(body.as_slice()),
            _ => None,
        })
        .expect("the shape")
}

/// Values as a bake gives them, and the ones that arithmetic treats apart: both
/// zeros, a sign change, a repeat, a value outside the domain.
fn probe_values() -> Vec<Num> {
    [0.37, 0.0, -0.0, 1.0, -0.613_208_7, 0.37, 6.25].into_iter().map(Num::from).collect()
}

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// `values` as values of a param with this record: an instance refuses a value outside the
/// domain of its param, and no clip or slider leaves the domain of the driver.
fn inside(param: &serde_json::Value, values: &[Num]) -> Vec<Num> {
    let numbers = |v: &serde_json::Value| -> Vec<f64> {
        v.as_array().into_iter().flatten().filter_map(serde_json::Value::as_f64).collect()
    };
    let domain = numbers(&param["domain"]);
    let at = |v: &Num| v.f().rem_euclid(1.0);
    match domain[..] {
        [lo, hi] if param.get("choice_labels").is_none() => {
            values.iter().map(|v| Num::from(lo + (hi - lo) * at(v))).collect()
        }
        [] => values.to_vec(),
        _ => values.iter().map(|v| Num::from(domain[(at(v) * domain.len() as f64) as usize])).collect(),
    }
}

/// What the check of the corpus met.
#[derive(Default)]
struct Counts {
    animated: u32,
    reused: u32,
    full: u32,
    clocks_full: u32,
    slims: u32,
    blockers: BTreeMap<String, u32>,
}

/// The check of one file.
fn rests_of(path: &Path) -> Counts {
    let (mut n, values) = (Counts::default(), probe_values());
    let src = std::fs::read_to_string(path).unwrap();
    let Ok(prog) = aitna_core::parse(&src) else { return n };
    let animates = |st: &Stmt| matches!(&st.kind, StmtKind::Shape { body, .. }
        if body.iter().any(|s| matches!(s.kind, StmtKind::Animate { .. })));
    if !prog.iter().any(animates) {
        return n;
    }
    n.animated += 1;
    for st in &prog {
        let StmtKind::Shape { name, body } = &st.kind else { continue };
        let a = Asset { shape: name, body, src: &src, prog: &prog, dir: path.parent(), params: Params::new(), resolver: None };
        let r = Resolver::default();
        let Ok(ir) = compile_static_with_params(name, body, &src, None, &a.params, &prog, a.dir, &r) else {
            continue;
        };
        for param in ir.drivers.keys() {
            let values = inside(&ir.params[param], &values);
            let (got, compiles) = a.sampled(param, &values);
            assert_eq!(got, a.full(param, &values), "{}::{name} at {param}", path.display());
            // The bake compares one value and then trusts the body with no geometry.
            if let (Some(slim), Ok(_)) = (joints_only(body, &prog, a.dir, &r, &[param.as_str()]), &got) {
                let b = Asset { body: &slim.body, prog: &slim.program, params: Params::new(), resolver: Some(&slim.resolver), ..a };
                assert_eq!(b.sampled(param, &values).0, got, "{}::{name} at {param}, slim", path.display());
                n.slims += 1;
            }
            let refused = dof_only(body, &prog, &[param.as_str()]).err();
            // The first value can fail, before a refused param asks for the second.
            if compiles == 1 && !(got.is_err() && refused.is_some()) {
                assert_eq!(refused, None, "{}::{name} at {param}", path.display());
                n.reused += 1;
            } else {
                let failed = got.is_err();
                assert!(failed || compiles as usize == values.len(), "{}::{name} at {param}", path.display());
                // `None`: the refusal is in a shape that the param goes into
                let why = refused.map_or("InTheInstance".to_string(), |b| format!("{b:?}"));
                let clock = |s: &Stmt| matches!(&s.kind, StmtKind::Animate { name, .. } if name == param);
                if body.iter().any(clock) {
                    eprintln!("{why}: {}::{name} at {param}", path.display());
                    n.clocks_full += 1;
                }
                *n.blockers.entry(why).or_default() += 1;
                n.full += 1;
            }
        }
    }
    n
}

/// Every param that drives a joint, in every shape of every file with an
/// `animate`. That includes each shape that an animated one instances.
#[test]
fn the_corpus_has_the_same_rests_bit_for_bit() {
    let mut files = Vec::new();
    // the models are for the daily run (`grammar_freeze/corpus.py`)
    let models: &[&str] = match std::env::var("AITNA_CORPUS") {
        Ok(v) if v == "daily" => &["aitna/gallery", "ide/src/examples"],
        _ => &[],
    };
    for dir in ["aitna/eval/programs", "aitna/eval/programs/lib", "aitna/assets/lib"].iter().chain(models) {
        let entries = std::fs::read_dir(repo().join(dir)).unwrap_or_else(|e| panic!("{dir}: {e}"));
        files.extend(entries.map(|e| e.unwrap().path()).filter(|p| p.extension().is_some_and(|x| x == "aitna")));
    }
    files.sort();
    // A file does not depend on another one, so each core takes the next file.
    let (next, all) = (AtomicUsize::new(0), Mutex::new(Vec::new()));
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
    std::thread::scope(|s| {
        for _ in 0..cores {
            s.spawn(|| {
                while let Some(path) = files.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let counts = rests_of(path);
                    all.lock().unwrap().push(counts);
                }
            });
        }
    });
    let all = all.into_inner().unwrap();
    assert_eq!(all.len(), files.len());
    let sum = |f: fn(&Counts) -> u32| all.iter().map(f).sum::<u32>();
    let (animated, reused, full) = (sum(|c| c.animated), sum(|c| c.reused), sum(|c| c.full));
    let (clocks_full, slims) = (sum(|c| c.clocks_full), sum(|c| c.slims));
    let mut blockers: BTreeMap<&str, u32> = BTreeMap::new();
    all.iter().flat_map(|c| &c.blockers).for_each(|(why, n)| *blockers.entry(why).or_default() += n);
    eprintln!("{animated} animated files: {reused} params by one compile, {full} by N: {blockers:?}");
    assert!(animated >= 90, "the corpus is there: {animated}");
    assert!(reused >= 130, "the corpus uses the one compile: {reused}");
    // Each clock of the corpus needs one compile. A new asset can break this with a
    // clock that moves geometry AND a joint; then say so here.
    assert_eq!(clocks_full, 0, "the clocks that need a compile per key");
    assert!(slims >= 50, "the corpus has parts that no joint needs: {slims}");
    assert!(full >= 10, "the corpus has params that need N compiles: {full}");
}

/// The bake itself: `tower_crane` has two coupled channels, so it needs three
/// compiles, the base one included. It ran 37 before.
#[test]
fn the_bake_of_tower_crane_runs_one_compile_per_coupled_channel() {
    let path = repo().join("aitna/eval/programs/tower_crane.aitna");
    let src = std::fs::read_to_string(&path).unwrap();
    let prog = aitna_core::parse(&src).unwrap();
    let body = shape_of(&prog, "tower_crane");
    let r = Resolver::default();
    let (out, t) =
        collect(native_clock, || aitna_core::anim::bake("tower_crane", body, &src, None, &prog, path.parent(), &r));
    let out = out.unwrap();
    assert_eq!(out.channels.coupled, ["slew", "trolley_pos"]);
    assert_eq!(t.stage_calls(Stage::Evaluate), 3);

    let base = Params::new();
    let ir = compile_static_with_params("tower_crane", body, &src, None, &base, &prog, path.parent(), &r).unwrap();
    let (clip, t) = collect(native_clock, || {
        aitna_core::anim::bake_clip("tower_crane", body, &src, None, &base, &prog, path.parent(), &r, &ir, aitna_core::anim::PREVIEW_KEYS)
    });
    assert!(clip.unwrap().animates());
    assert_eq!(t.stage_calls(Stage::Evaluate), 2);
}

/// A machine with two arms, one a mirror image, and a `fn` that reads the clock (AF-481).
/// One compile gives the joints at all keys, also with a mount that the clock turns.
#[test]
fn the_clip_of_a_machine_with_two_sides_runs_one_compile_for_the_joints() {
    let hinge = "to:(axis(segment((0, 0, 0), (0, 1, 0))))";
    let file = |tilt: &str, right: &str| {
        format!(
            "let shoulder: Vec3 = (4.1, 0, 0.05)\narm = shape {{\n  param bend: angle = 0\n  param tilt: angle = 0\n  part base = cube(0.1){tilt}\n  \
             part fore = cyl(0.05, 0.4)\n  part plate = cube(0.05)\n  joint swing = hinge base {hinge} -> t = bend / 2\n  \
             joint elbow = hinge fore {hinge} -> t = bend\n}}\n\
             machine = shape {{\n  param t: ratio in 0..1 = 0\n  let a: Scalar = min(max((t + shoulder.z) / 0.4, 0), 1)\n  \
             fn side_at(x: Scalar): Scalar = x + 0.3 * a\n  part body = cube(1)\n  \
             part right = arm(bend: side_at(0.2){right}) |> move((0.6, 0, 0.5))\n  \
             part left = arm(bend: side_at(0.1)) |> scale((-1, 1, 1)) |> move((-0.6, 0, 0.5))\n  \
             part lid = cube(0.1)\n  joint turn = hinge lid {hinge} -> r = side_at(0.2)\n  \
             animate t loop period: 4\n}}\n"
        )
    };
    let r = Resolver::default();
    let clip = |src: &str| {
        let prog = prog_of(src);
        let (body, base) = (shape_of(&prog, "machine"), Params::new());
        let ir = compile_static_with_params("machine", body, src, None, &base, &prog, None, &r).unwrap();
        let (clip, t) = collect(native_clock, || {
            aitna_core::anim::bake_clip("machine", body, src, None, &base, &prog, None, &r, &ir, aitna_core::anim::KeyRate::Count(192))
        });
        assert!(clip.unwrap().animates());
        (t.stage_calls(Stage::Evaluate), t.joint_rests)
    };
    let (compiles, rests) = clip(&file("", ""));
    // One gives all the keys. The compile of the caller reads the exact number of the author,
    // so a last bit can differ from it, and one more full compile then gives the comparison.
    assert!(compiles == rests.alone && compiles <= 2, "{rests:?}");
    // The joints take two: their own and one more full compile to compare. The mount is a
    // part that moves, so it needs the others.
    let (_, joints) = clip(&file(" |> rotx(tilt)", ", tilt: a"));
    assert!(joints.alone <= 3, "{joints:?}");
    // A comparison is a blocker, so each key needs a compile. It has the parts that a joint
    // needs, and no more.
    let (_, joints) = clip(&file("", "").replace("t + shoulder.z", "(t < 0.2) * t + shoulder.z"));
    assert!(joints.alone > 100 && joints.alone - joints.reduced <= 2, "{joints:?}");
}

/// A shape with one driven slide. `{…}` marks the places a case fills in.
fn program(file: &str, body: &str, dof: &str) -> String {
    format!(
        "{file}\ns = shape {{\n  param p: distance in 0..1 = 0.25\n  param q: distance in 0..1 = 0.5\n  \
         {body}\n  part host = box((-1, -1, -0.1), (1, 1, 0))\n  \
         part cart = box((-0.1, -0.1, 0), (0.1, 0.1, 0.2))\n  \
         joint run = slide cart to:(segment((0, 0, 0), (0.6, 0, 0))) -> d = {dof}\n}}\n"
    )
}

fn prog_of(src: &str) -> Vec<Stmt> {
    aitna_core::parse(src).unwrap_or_else(|e| panic!("{e:?}\n{src}"))
}

/// Check one program, and return the verdict and the compile count.
fn verdict(src: &str, params: &Params) -> (Result<Vec<String>, Blocker>, u32) {
    let prog = aitna_core::parse(src).unwrap_or_else(|e| panic!("{e:?}\n{src}"));
    let body = shape_of(&prog, "s");
    let a = Asset { shape: "s", body, src, prog: &prog, dir: None, params: params.clone(), resolver: None };
    let values = probe_values();
    let (got, compiles) = a.sampled("p", &values);
    assert_eq!(got, a.full("p", &values), "{src}");
    let v = dof_only(body, &prog, &["p"]).map(|r| {
        let mut s: Vec<String> = r.lets.into_iter().collect();
        s.sort();
        s
    });
    (v, compiles)
}

#[test]
fn a_param_that_moves_dofs_alone_needs_one_compile() {
    let none = Params::new();
    let n = probe_values().len();
    let distinct = |src: &str, params: &Params| {
        let prog = aitna_core::parse(src).unwrap();
        let a = Asset { shape: "s", body: shape_of(&prog, "s"), src, prog: &prog, dir: None, params: params.clone(), resolver: None };
        let rests = a.full("p", &probe_values()).unwrap();
        rests.iter().map(|m| m["run"]).collect::<std::collections::BTreeSet<_>>().len()
    };
    for (body, dof, readers) in [
        ("", "p", &[][..]),
        ("", "-p * 2 + q / 3", &[]),
        ("", "0.35 * sin(2 * p) + max(0, cos(p)) * tau", &[]),
        // a chain of `let`s, declared out of order, one of them read by nobody
        ("let b = a + q\n  let a = p * 2\n  let c = a", "b", &["a", "b", "c"]),
        // a second joint, and an `animate` that names the param
        ("part arm = cyl(0.1, 1)\n  joint j = hinge arm to:(segment((0, 0, 0), (0, 0, 1))) -> t = p * p", "p", &[]),
        ("animate p loop period: 2", "p", &[]),
        // `fn`s: of the shape, with a block, with the name of the param as a parameter
        ("fn f(x: Scalar): Scalar = x * q\n  fn g(p: Scalar): Scalar = { let m = f(p)  result m * m }", "g(p) + f(x: p)", &[]),
        ("let k = { let m = p  result m * 2 }", "k", &["k"]),
        // `fn`s that read the param, or a `let` of it, or another such `fn`
        ("fn f(x: Scalar): Scalar = x * p\n  let k = f(2)", "p + k", &["k"]),
        ("let k = p * p\n  fn f(x: Scalar): Scalar = { let m = x + 0.3 * k  result m }\n  \
          fn g(x: Scalar): Scalar = f(x) + q", "g(0.2)", &["k"]),
        ("fn f(x: Scalar): Scalar = 3 + x * p\n  \
          finish cart with:material(name: \"m\", base_colour: (0.5, 0, 0), emission_strength: f(1))", "p", &[]),
        // what reads no param is a constant, whatever it is; a vector and its component
        ("let sh: Vec3 = (4.1, 0, 5)\n  let w = p - sh.z", "atan2(w, -sh.x) + (q < 0.4) * 2", &["w"]),
        ("let v: Vec3 = (p, 0, 2 * p) - (0, q, 1)\n  let w = v.z", "w + (p, 0, q).x", &["v", "w"]),
        ("fn f(v: Vec3): Scalar = v.x * 2\n  let w = f((p, 1, 1))", "w", &["w"]),
        // materials: in the `finish`, through `let`s, in a cycle, from a scalar `let`
        ("finish cart with:material(name: \"m\", base_colour: (0.5, 0, 0), emission_strength: 3 + p * p)", "p", &[]),
        ("let g = p * p\n  let m = material(name: \"m\", base_colour: (0.5, 0, 0), emission_strength: 3 + g)\n  let n = m\n  \
          finish cart with:[n, material(name: \"o\", base_colour: (0, 0, 1))]", "g", &["g", "m", "n"]),
        // a `fn`, a `where` and a `param` that read another param
        ("fn f(x: Scalar): Scalar = x * q\n  param r: distance = q\n  where q < 2\n  let g = f(q)", "p + r", &[]),
    ] {
        let src = program("", body, dof);
        let (v, compiles) = verdict(&src, &none);
        assert_eq!(v.as_deref(), Ok(&readers.iter().map(|s| s.to_string()).collect::<Vec<_>>()[..]), "{src}");
        assert_eq!(compiles, 1, "{src}");
        assert!(distinct(&src, &none) > n / 2, "the DOF moves: {src}");
        // over a session binding, which also holds an old value of the param
        let session = Params::from([("p".into(), Num::from(0.9)), ("q".into(), Num::from(0.7))]);
        assert_eq!(verdict(&src, &session).1, 1, "{src}");
    }
}

/// The name of the param has another meaning elsewhere: the head of a call, a binder,
/// a local of a block. None of them reads the param. The value of a local does.
#[test]
fn another_thing_with_the_name_of_the_param_is_no_read() {
    let one = |file: &str, body: &str| {
        let src = program(file, body, "sweep").replace("param p:", "param sweep:");
        let prog = prog_of(&src);
        let a = Asset { shape: "s", body: shape_of(&prog, "s"), src: &src, prog: &prog, dir: None, params: Params::new(), resolver: None };
        let full = a.full("sweep", &probe_values());
        assert!(full.is_ok(), "{full:?}\n{src}");
        let (got, compiles) = a.sampled("sweep", &probe_values());
        assert_eq!(got, full, "{src}");
        compiles
    };
    for (file, body) in [
        ("fn rail(r: Scalar): Solid = sweep(disc(r)) along (segment((0, 0, 0), (0, 0, 1)))", "part g = rail(0.1)"),
        ("", "part g = sweep(disc(0.1)) along (segment((0, 0, 0), (0, 0, 1)))"),
        ("fn f(x: Scalar): Scalar = {\n  let sweep = x * 2\n  result sweep + 1\n}", "part g = cube(f(1))"),
        ("", "part g = map(count: 2) of { sweep: index -> cube(1 + sweep) }"),
    ] {
        assert_eq!(one(file, body), 1, "{file}\n{body}");
    }
    for body in [
        "part g = map(count: 2) of { i: index -> let sweep = sweep + 1\n  result cube(2 + sweep) }",
        "part g = map(count: 2) of { i: index -> let k = sweep\n  let sweep = 1\n  result cube(2 + k + sweep) }",
    ] {
        assert_eq!(one("", body) as usize, probe_values().len(), "{body}");
    }
}

/// A DOF that fails at SOME values freezes at 0 there and moves at the others.
#[test]
fn a_dof_that_fails_at_one_value_moves_at_the_next() {
    for (body, dof) in [("", "1 / p"), ("let k = 1 / p\n  let m = k + 1", "m"), ("", "√(p)")] {
        let src = program("", body, dof);
        let (v, compiles) = verdict(&src, &Params::new());
        assert!(v.is_ok(), "{src}");
        assert_eq!(compiles, 1, "{src}");
        let prog = aitna_core::parse(&src).unwrap();
        let a = Asset { shape: "s", body: shape_of(&prog, "s"), src: &src, prog: &prog, dir: None, params: Params::new(), resolver: None };
        let rests = a.full("p", &probe_values()).unwrap();
        // 0.37 moves, a zero or a negative value freezes, 1.0 moves again
        assert!(rests[0]["run"] != 0 && rests[3]["run"] != 0, "{src}");
        assert!(rests[2]["run"] == 0 || rests[4]["run"] == 0, "{src}");
    }
}

/// One program per reason to compile each value.
#[test]
fn each_other_read_of_the_param_needs_a_compile_per_value() {
    use Blocker::*;
    let arm = "part arm = cyl(0.1, 1)\n  ";
    let sub = "sub = shape {\n  param x: angle = 0\n  part leaf = cyl(0.1, 1)\n  \
               joint j = hinge leaf to:(segment((0, 0, 0), (0, 0, 1))) -> t = x\n}\n";
    let face = "(planar(normal: (0, 0, 1)) on host)";
    let on = |s: &str| format!("{arm}{s}");
    let cases: Vec<(Blocker, &str, String, &str)> = vec![
        (Geometry, "", "part g = cube((p + 1, 1, 1))".into(), "p"),
        (Geometry, "", "let w = p + 1\n  part g = cube((w, 1, 1))".into(), "p"),
        (Geometry, "", "anchor a = point(p, 0, 0)".into(), "p"),
        // the head of a call
        (Geometry, "", "anchor a = p.f(1)".into(), "p"),
        // beside the argument of an instance: its pose, the frames of its copies, a
        // local that hides a name
        (Geometry, sub, "part g = ring(count: 2, radius: 1 + p) of { i -> sub(x: p * i) }".into(), "p"),
        (Geometry, sub, "part g = ring(count: 2, radius: 1) of { i -> let q = p\n  let q = i\n  result sub(x: q) }".into(), "p"),
        (Relief, "", format!("surface m = disc(0.1) on {face}\n  emboss m depth:(0.01 + p * 0.001)"), "p"),
        (Attach, "", on(&format!("attach arm to:{face} at:(p, 0.5)")), "p"),
        // the length of the segment scales the rest of a fraction DOF
        (JointMount, "", on("joint j = slide arm to:(segment((0, 0, 0), (0, 0, p))) -> t = q"), "p"),
        (JointMount, sub, "joint j = hinge sub(x: p) to:(segment((0, 0, 0), (0, 0, 1))) -> t = q".into(), "p"),
        (FreeDof, "", on("joint j = hinge arm to:(segment((0, 0, 0), (0, 0, 1))) -> t: angle in 0..1 rest: p"), "p"),
        (FreeDof, "", on("joint j = hinge arm to:(segment((0, 0, 0), (0, 0, 1))) -> t: angle in 0..p rest: 0"), "p"),
        // the DOF reads `p` through the default of another param
        (ParamMeta, "", "param r: distance = p * 2".into(), "p + r"),
        (Where, "", "where p < 2".into(), "p"),
        (Finish, "", "finish (planar(normal: (p, 0, 1)) on cart) with:material(name: \"m\", base_colour: (1, 0, 0))".into(), "p"),
        // a material that something else than a `finish` reads
        (Arithmetic, "", "let m = material(name: \"m\", base_colour: (p, 0, 0))".into(), "m"),
        // a `fn` that reads the param, where its call is no DOF and no argument
        (Geometry, "", "fn f(x: Scalar): Scalar = x * p\n  part g = cube((f(2) + 1, 1, 1))".into(), "p"),
        (Attach, "", on(&format!("fn f(x: Scalar): Scalar = x * p\n  attach arm to:{face} at:(f(1), 0.5)")), "p"),
        (FreeDof, "", on("fn f(x: Scalar): Scalar = x * p\n  joint j = hinge arm to:(segment((0, 0, 0), (0, 0, 1))) -> t: angle in 0..1 rest: f(1)"), "p"),
        (Arithmetic, "", "fn f(x: Scalar): Scalar = (p < 0.5) * x\n  let k = f(2)".into(), "p + k"),
        (Declaration, "", "fn f(x: Scalar): Scalar = x * p\n  fn f(x: Scalar): Scalar = x".into(), "f(1)"),
        (Animate, "", "animate q loop period:(1 + p)".into(), "p"),
        (Arithmetic, "", "fn f(x: Scalar): Scalar = (x < 0.5) * 2".into(), "f(p)"),
        (Arithmetic, "fn f(x: Scalar): Scalar = clamp(x, 0, 1)", String::new(), "f(p)"),
        (Arithmetic, "", String::new(), "if(p < 0.5, 1, 2)"),
        (Arithmetic, "", String::new(), "(p < 0.5) * 2"),
        // a builtin outside the list, and one with a surplus argument
        (Arithmetic, "", String::new(), "clamp(p, 0, 0.5)"),
        (Arithmetic, "", String::new(), "sin(p, q)"),
        // a name of the file scope that the shape reads through its own `p`
        (FileScope, "let twice = p * 2", String::new(), "p + twice"),
        (FileScope, "let p = 3", String::new(), "p"),
        // which of two declarations the DOF reads is not decided here
        (Declaration, "", "let k = p\n  let k = q".into(), "k"),
        (Declaration, "", "let p = 2".into(), "p"),
    ];
    for (want, file, body, dof) in &cases {
        let src = program(file, body, dof);
        let (v, compiles) = verdict(&src, &Params::new());
        assert_eq!(v, Err(*want), "{src}");
        let prog = prog_of(&src);
        let a = Asset { shape: "s", body: shape_of(&prog, "s"), src: &src, prog: &prog, dir: None, params: Params::new(), resolver: None };
        assert!(a.full("p", &probe_values()).is_ok(), "{:?}\n{src}", a.full("p", &probe_values()));
        assert_eq!(compiles as usize, probe_values().len(), "{src}");
    }
    // a name that the shape does not declare as a param
    let prog = aitna_core::parse(&program("", "let k = q", "k")).unwrap();
    for name in ["k", "nobody"] {
        assert_eq!(dof_only(shape_of(&prog, "s"), &prog, &[name]).unwrap_err(), Declaration, "{name}");
    }
}

/// The error of a value is the error that the compile at this value gives, in the
/// one-compile case and in the other.
#[test]
fn an_error_is_the_error_of_the_compile() {
    for (file, body, compiles) in [
        // before the joint layer, at each value
        ("", "part g = cube((nobody, 1, 1))", 1),
        // after the joint layer, at each value
        ("", "finish cart with:material(name: \"m\", base_colour: (nobody, 0, 0))", 1),
        // at the values that make `p` zero: the first value compiles
        ("sub = shape {\n  param x: distance = 0\n  part leaf = cyl(0.1, 1)\n}", "part g = sub(x: 1 / p)", 2),
        // a material that fails at a later value
        ("", "finish cart with:material(name: \"m\", base_colour: (0.5, 0, 0), emission_strength: 1 / p)", 2),
        ("", "let m = material(name: \"m\", base_colour: (0.5, 0, 0), emission_strength: 1 / p)\n  finish cart with:m", 2),
        ("sub = shape {\n  param x: distance = 0\n  part leaf = cyl(0.1, 1)\n}",
         "part g = ring(count: 2, radius: 1) of { i -> let k = i / p  result sub(x: k) }", 2),
    ] {
        let src = program(file, body, "p");
        let prog = aitna_core::parse(&src).unwrap();
        let a = Asset { shape: "s", body: shape_of(&prog, "s"), src: &src, prog: &prog, dir: None, params: Params::new(), resolver: None };
        let full = a.full("p", &probe_values());
        assert!(full.is_err(), "the program fails: {src}");
        assert_eq!(a.sampled("p", &probe_values()), (full, compiles), "{src}");
    }
}

/// A slide, a travel, a ratio hinge and an instance of a second shape. `x` and `y`
/// reach DOFs alone.
const ARM: &str = "tip = shape {
  param y: ratio = 0
  part pin = cyl(0.02, 0.1)
  part cap = cyl(0.02, 0.1) |> move((0, 0, 0.2))
  joint turn = hinge pin to:(segment((0, 0, 0), (0, 0, 1))) -> t = y
  joint lift = slide cap on turn to:(segment((0, 0, 0), (0, 0, 0.3))) -> d = 1 / y
}
arm = shape {
  param x: distance = 0
  param size: distance = 0.1
  let half = x / 2
  fn wave(a: Scalar): Scalar = sin(a) * size
  part leaf = cube((size, 0.1, 0.1))
  part rider = cyl(0.02, 0.1)
  part end = tip(y: half * half)
  part ends = linear(count: 2, offset: (0, 0.3, 0)) of { i -> tip(y: x + i) }
  anchor foot = frame(origin: (0, 0, 0), normal: (0, 0, -1), up: (1, 0, 0))
  joint out = slide leaf to:(segment((0, 0, 0), (0.6, 0, 0))) -> d = wave(half)
  joint run = travel rider to:(arc((0, 0, 0), 0.5, 0, 1)) -> s = x
}
tilt = shape {
  param z: distance = 0
  part foot = cube(0.1)
  part mount = cube(0.1) |> rotx(z) |> move((0, z, 0))
  part end = tip(y: 0.5) |> rotx(z)
  joint spin = hinge mount to:(segment((0, 0, 0), (1, 0, 0))) -> t = z
  finish mount with:material(base_colour: (1, 0, 0))
}
";

/// The joints of an instance, through each form that the harvest takes.
#[test]
fn a_param_that_moves_the_dofs_of_an_instance_needs_one_compile() {
    let face = "(planar(normal: (0, 0, 1)) on host)";
    for (body, joints) in [
        ("part g = arm(x: p)".to_string(), 8),
        ("part g = arm(p)".into(), 8),
        ("let k = p * 2\n  part g = arm(x: k + q)".into(), 8),
        // a `fn` that reads the param, in an argument and in a block
        ("fn at(y: Scalar): Scalar = y + p\n  part g = arm(x: at(q))".into(), 8),
        ("fn at(y: Scalar): Scalar = y + p\n  \
          part g = map(count: 2) of { i -> let a = at(i)  result arm(x: a * a) }".into(), 16),
        // a pose, a mirror, and a scale that stretches each slide
        ("part g = arm(x: p) |> rotz(0.3) |> move((1, q, 0))".into(), 8),
        ("part g = arm(x: p) |> scale(2)".into(), 8),
        ("part g = arm(x: p) |> scale((1, 2, 3)) |> rotx(1)".into(), 8),
        ("part g = mirror(axis: x) of { arm(x: p) |> scale(3 / 7) }".into(), 16),
        // the stamps, with the index in the argument
        ("part g = ring(count: 3, radius: 1) of { i -> arm(x: p + i / 3) }".into(), 24),
        ("part g = place(ring(count: 3, radius: 1)) of { i -> arm(x: p * i) |> rotz(i) }".into(), 24),
        ("part g = linear(count: 2, offset: (1, 0, 0)) of { i -> arm(x: p + i) }".into(), 16),
        ("part g = map(count: 2) of { i -> arm(x: p, size: 0.1 + i / 10) }".into(), 16),
        ("part g = chain(count: 3, gap: 0.1) of { i -> arm(x: p * i) }".into(), 24),
        ("part g = linear(count: 3, offset: (1, 0, 0)) of [arm(x: p), arm(x: q)]".into(), 24),
        // a block, and a stamp in a stamp
        ("part g = map(count: 2) of { i -> let a = p + i\n  let b = a * a\n  result arm(x: b) }".into(), 16),
        ("part g = map(count: 2) of { i -> let a = p * i  result ring(count: 2, radius: 1) of { j -> \
          let b = a + j  result arm(x: a + b) } }".into(), 32),
        // the param moves the instance as one body, and a part inside it
        ("part g = arm(x: p) |> rotz(p) |> move((p, 0, q))".into(), 8),
        ("let far = (0, p, 0)\n  part g = arm(x: q) |> scale(2) |> move(far)".into(), 8),
        ("part g = tilt(z: p)".into(), 3),
        ("part g = ring(count: 2, radius: 1) of { i -> tilt(z: p * i) }".into(), 6),
        // a subject that an `attach` or a `by:` seats
        (format!("attach arm(x: p) to:({face} @ center) by:foot"), 8),
        (format!("joint j = spin arm(x: p) to:({face} @ center) by:foot -> t = p"), 9),
    ] {
        let src = program(ARM, &body, "p");
        let prog = aitna_core::parse(&src).unwrap_or_else(|e| panic!("{e:?}\n{src}"));
        let a = Asset { shape: "s", body: shape_of(&prog, "s"), src: &src, prog: &prog, dir: None, params: Params::new(), resolver: None };
        let values = probe_values();
        let full = a.full("p", &values);
        let first = &full.as_ref().unwrap_or_else(|e| panic!("{e}\n{src}"))[0];
        assert_eq!(first.len(), joints + 1, "{src}\n{:?}", first.keys());
        assert_eq!(a.sampled("p", &values), (full, 1), "{src}");
    }
}

/// The sub-shape decides about its own param. A refusal there, at any depth, gives
/// one compile for each value.
#[test]
fn an_instance_whose_param_moves_more_than_dofs_needs_a_compile_per_value() {
    let shell = "mid = shape {\n  param z: ratio = 0\n  part a = arm(x: 0.1, size: 0.2 + z)\n  \
                 part b = arm(x: z)\n}\nlet file_scope = 2\n\
                 loose = shape {\n  param p: ratio = 0.5\n  param x: ratio = p\n  part leaf = cyl(0.1, 1)\n  \
                 joint j = hinge leaf to:(segment((0, 0, 0), (0, 0, 1))) -> t = x\n}\n";
    for body in [
        "part g = arm(x: 0, size: 0.1 + p * p)",
        // a size that the param changes stretches the slides, under a turn too
        "part g = arm(x: 0.1) |> scale(1 + p * p)",
        "part g = arm(x: 0.1) |> rotz(p) |> scale((1, 2, 3))",
        // the place of the posed part is read: by a segment, by a seat, through the instance
        "part g = cube(0.1) |> move((0, p, 0))\n  surface face = planar(normal: (0, 0, 1)) on g\n  \
         part hat = cube(0.1)\n  attach hat to:(face @ center)",
        "part g = tilt(z: p)\n  surface face = planar(normal: (0, 0, 1)) on g\n  \
         part hat = cube(0.1)\n  attach hat to:(face @ center)",
        "part g = arm(x: 0.1) |> rotate(p, (0, 0, 1), about: center)",
        // a pose that fails at one value: the part and its joint are not there
        "part g = cube(0.1) |> move((1 / p, 0, 0))\n  \
         joint j = hinge g to:(segment((0, 0, 0), (0, 0, 1))) -> t = q",
        "part g = mid(z: p)",
        "part g = ring(count: 2, radius: 1) of { i -> mid(z: p * i) }",
        // the default of the sub-shape reads the param that the call moves
        "part g = loose(p: p)",
        // the harvest does not take the second of two equal subjects
        "part g = arm(x: p)\n  joint j = hinge arm(x: p) to:(segment((0, 0, 0), (0, 0, 1))) -> t = q",
    ] {
        let src = program(&format!("{ARM}{shell}"), body, "p");
        let prog = aitna_core::parse(&src).unwrap_or_else(|e| panic!("{e:?}\n{src}"));
        let a = Asset { shape: "s", body: shape_of(&prog, "s"), src: &src, prog: &prog, dir: None, params: Params::new(), resolver: None };
        let values = probe_values();
        let full = a.full("p", &values);
        assert!(full.is_ok(), "{full:?}\n{src}");
        assert_eq!(a.sampled("p", &values), (full, values.len() as u32), "{src}");
    }
}

/// The record counts the values that shared a compile and the ones that did not.
#[test]
fn the_record_counts_the_compiles() {
    let count = |body: &str| {
        let src = program(ARM, body, "p");
        let prog = aitna_core::parse(&src).unwrap();
        let a = Asset { shape: "s", body: shape_of(&prog, "s"), src: &src, prog: &prog, dir: None, params: Params::new(), resolver: None };
        let r = Resolver::default();
        let (_, t) = collect(native_clock, || {
            joint_rests(a.shape, a.body, a.src, None, &a.params, a.prog, a.dir, &r, "p", &probe_values()).unwrap()
        });
        (t.joint_rests.shared, t.joint_rests.alone)
    };
    assert_eq!(count("part g = arm(x: p)"), (6, 1));
    assert_eq!(count("part g = arm(size: 1 + p * p)"), (0, 7));
}

/// The compile for the joints alone leaves out each statement that no joint needs.
#[test]
fn the_joints_alone_need_few_statements() {
    let src = "wing = shape {\n  part w = cube(0.1)\n}\n\
               s = shape {\n  param a: angle in 0..tau = 0\n  param k: ratio in 0..2 = 1\n  \
               let rail: Path = segment((0, 0, 0), (0, 1, 0))\n  \
               let made = wing()\n  \
               fn block(x: distance): Solid = cube(x)\n  \
               part post = block(0.2)\n  \
               surface top = planar(normal: (0, 0, 1)) on post\n  \
               part arm = cube(0.1)\n  \
               part rider = cube(0.1)\n  \
               part crowd = block(k)\n  \
               part hat = cube(0.1)\n  \
               part one = made\n  \
               part pair = mirror(axis: x) of { wing }\n  \
               attach arm to:(top @ center)\n  \
               attach hat to:(top @ center)\n  \
               joint turn = hinge arm to:axis(line(1)) -> t = a\n  \
               joint run = slide rider to:rail -> r = a / tau\n  \
               finish crowd with:material(base_colour: (1, 0, 0))\n  \
               finish arm with:material(base_colour: (1, 0, 0))\n}\n";
    let prog = prog_of(src);
    let body = shape_of(&prog, "s");
    let slim = joints_only(body, &prog, None, &Resolver::default(), &["a"]).expect("the crowd goes");
    let names: Vec<&str> = slim
        .body
        .iter()
        .filter_map(|st| match &st.kind {
            StmtKind::Named { name, .. } => Some(name.as_str()),
            StmtKind::Attach { .. } => Some("attach"),
            StmtKind::Finish { .. } => Some("finish"),
            _ => None,
        })
        .collect();
    assert_eq!(names, ["post", "top", "arm", "rider", "one", "pair", "attach"]);
    // `k` reaches geometry, so one comparison is not enough
    assert!(!slim.touches && joints_only(body, &prog, None, &Resolver::default(), &["k"]).expect("the crowd goes").touches);
}

/// The parts of the shape `name` of a slim file.
fn parts_of(slim: &Slim, name: &str) -> Vec<String> {
    let part = |st: &Stmt| match &st.kind {
        StmtKind::Named { tag: aitna_core::ast::NamedTag::Part, name, .. } => Some(name.clone()),
        _ => None,
    };
    shape_of(&slim.program, name).iter().filter_map(part).collect()
}

/// A nested shape loses its parts too, and it stays complete where something reads or moves
/// the geometry of its instance (AF-468).
#[test]
fn a_nested_shape_keeps_what_the_compile_is_read_for() {
    let file = |top: &str| {
        format!(
            "leg = shape {{\n  param q: ratio in 0..1 = 0\n  part foot = cube(0.1)\n  part shin = cube(0.2)\n  \
             part still = cube(0.3)\n  part grow = cube(0.1 + q)\n  anchor sole = foot @ center\n  \
             joint knee = hinge shin to:(axis(segment((0, 0, 0), (0, 0, 1)))) -> k = 2 * q\n}}\n\
             s = shape {{\n  param a: ratio in 0..1 = 0\n  part other = cube(1)\n{top}\n}}\n"
        )
    };
    let slim = |top: &str, joints: bool| {
        let src = file(top);
        let prog = prog_of(&src);
        let body = shape_of(&prog, "s");
        let s = if joints { joints_only(body, &prog, None, &Resolver::default(), &["a"]) } else { parts_only(body, &prog, None, &Resolver::default(), &["a"]) };
        parts_of(&s.expect("`other` goes"), "leg")
    };
    let all = ["foot", "shin", "still", "grow"];
    let plain = "  part one = leg(q: a)";
    assert_eq!(slim(plain, true), ["shin"]);
    // the joint that the channel drives stays, with its part
    assert_eq!(slim(plain, false), ["shin", "grow"]);
    // a port that another shape reads keeps the part under it
    let port = "  part one = leg(q: a)\n  part cup = cube(0.1)\n  attach cup to:one.sole";
    assert_eq!(slim(port, false), ["foot", "shin", "grow"]);
    // the geometry of the instance is an operand
    let read = "  part one = leg(q: a)\n  anchor top = planar(normal: (0, 0, 1)) on one\n  part hat = cube(0.1)\n  \
                joint turn = hinge hat to:(top @ center) -> t = a";
    assert_eq!(slim(read, true), all);
    // a pose is a matrix, and a size that no param reaches is one too: both sides of a machine
    for pose in ["scale((-1, 1, 1)) |> move((1, 0, 0))", "scale(size) |> rotz(1)", "scale(wide(2))"] {
        let sides = format!(
            "  let size = 2\n  fn wide(x: Scalar): Vec3 = (x, 1, 1)\n  part one = leg(q: a)\n  \
             part two = leg(q: a) |> {pose}\n  let made = leg(q: a) |> {pose}\n  part three = made"
        );
        assert_eq!(slim(&sides, true), ["shin"], "{pose}");
        assert_eq!(slim(&sides, false), ["shin", "grow"], "{pose}");
    }
    // these measure the instance
    for pose in ["rotate(1, (0, 0, 1), about: center)", "align(z: min)"] {
        assert_eq!(slim(&format!("  part one = leg(q: a) |> {pose}"), true), all, "{pose}");
    }
    // the channel moves the instance as one body, so each part of it moves
    let moved = "  part one = leg(q: a) |> move((a, 0, 0))";
    assert_eq!(slim(moved, false), all);
}

/// The default of a param can read another param, and the channel goes on into a deeper shape
/// through it: `gun(size: 1 + a)` moves `flex`, and `flex` moves the barrel.
#[test]
fn a_default_carries_the_channel_into_a_deeper_shape() {
    let src = "barrel = shape {\n  param f: ratio in 0..4 = 0\n  part pipe = cube(0.1)\n  part still = cube(0.3)\n  \
               part grow = cube(0.1 + f)\n  joint kick = hinge pipe to:(axis(segment((0, 0, 0), (0, 0, 1)))) -> k = f\n}\n\
               gun = shape {\n  param size: ratio in 0..4 = 1\n  param flex: ratio in 0..4 = size / 2\n  \
               part one = barrel(f: flex)\n}\n\
               s = shape {\n  param a: ratio in 0..1 = 0\n  part other = cube(1)\n  part arm = gun(size: 1 + a)\n}\n";
    let prog = prog_of(src);
    let (body, r) = (shape_of(&prog, "s"), Resolver::default());
    let parts = parts_only(body, &prog, None, &r, &["a"]).expect("`other` goes");
    assert_eq!(parts_of(&parts, "barrel"), ["pipe", "grow"]);
    let slim = joints_only(body, &prog, None, &r, &["a"]).expect("`other` goes");
    assert_eq!(parts_of(&slim, "barrel"), ["pipe"]);
    let values = inside(&serde_json::json!({ "domain": [0.0, 1.0] }), &probe_values());
    let a = Asset { shape: "s", body, src, prog: &prog, dir: None, params: Params::new(), resolver: None };
    let b = Asset { body: &slim.body, prog: &slim.program, params: Params::new(), resolver: Some(&slim.resolver), ..a };
    let full = a.full("a", &values);
    assert_eq!(b.sampled("a", &values).0, full);
    let moves: std::collections::BTreeSet<u64> = full.unwrap().iter().flat_map(|m| m.values().copied()).collect();
    assert!(moves.len() > 3, "the kick follows the channel");
}

/// The shape of an imported file loses its parts in the same way, and the file on the disk
/// stays as it is. An import with no `as` has the name of its file (AF-468).
#[test]
fn an_imported_shape_loses_its_parts_too() {
    let mut r = Resolver::confined(Path::new("/ws"));
    let kit = "leg = shape {\n  param q: ratio in 0..1 = 0\n  part shin = cube(0.2)\n  part still = cube(0.3)\n  \
               part grow = cube(0.1 + q)\n  \
               joint knee = hinge shin to:(axis(segment((0, 0, 0), (0, 0, 1)))) -> k = 2 * q\n}\n";
    r.add_overlay(Path::new("/ws"), "kit", kit);
    r.add_overlay(Path::new("/ws"), "mid", "import \"kit\" as k\nhip = shape {\n  param h: ratio in 0..1 = 0\n  \
                  part bone = cube(0.4)\n  part leg = k.leg(q: h)\n}\n");
    let src = "import \"mid\"\ns = shape {\n  param a: ratio in 0..1 = 0\n  part other = cube(1)\n  \
               part one = mid.hip(h: a)\n}\n";
    let (prog, dir) = (prog_of(src), Some(Path::new("/ws")));
    let body = shape_of(&prog, "s");
    let slim = joints_only(body, &prog, dir, &r, &["a"]).expect("`other` goes");
    let parts = |file: &str, shape: &str| {
        let m = &slim.resolver.prepared[&PathBuf::from(format!("/ws/{file}.aitna"))];
        let part = |st: &Stmt| match &st.kind {
            StmtKind::Named { tag: aitna_core::ast::NamedTag::Part, name, .. } => Some(name.clone()),
            _ => None,
        };
        shape_of(&m.nodes, shape).iter().filter_map(part).collect::<Vec<_>>()
    };
    assert_eq!(parts("mid", "hip"), ["leg"]);
    assert_eq!(parts("kit", "leg"), ["shin"]);
    let values = probe_values();
    let values = inside(&serde_json::json!({ "domain": [0.0, 1.0] }), &values);
    let a = Asset { shape: "s", body, src, prog: &prog, dir, params: Params::new(), resolver: Some(&r) };
    let b = Asset { body: &slim.body, prog: &slim.program, params: Params::new(), resolver: Some(&slim.resolver), ..a };
    let (rests, compiles) = b.sampled("a", &values);
    assert_eq!(rests, a.full("a", &values));
    assert_eq!(compiles, 1);
    assert!(rests.unwrap()[0].len() == 1, "the knee");
}
