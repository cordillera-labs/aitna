//! Two laws of the search for a clash (`review/clash/seek.rs`). The Python reference has no search, so
//! no gate compares it with another kernel.
//!
//! 1. **A clash is true.** At the pose that a row names, the boolean `a ∩ b` of the two parts has a volume.
//!    The boolean shares no code with the distance and the depth that the review reads.
//! 2. **The search only adds.** Each pair that the review has without the search, it has with it.

use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};

use aitna_core::ir::AssetIR;
use aitna_core::mat4::Mat4;
use aitna_core::review::options::Target;
use aitna_core::review::{Clash, ClashSamples, Options, Shapes, Tier};
use aitna_core::{csg, mass, realize, rigmath};

/// A machine of 1 to 4 arms, each a chain of 1 to 4 bars on hinges and slides, and some posts.
fn machine(seed: u64) -> String {
    let mut state = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
    let mut next = || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state >> 11) as f64 / (1u64 << 53) as f64
    };
    let mut between = |lo: f64, hi: f64| lo + (hi - lo) * next();
    let p = |v: [f64; 3]| format!("({:.4}, {:.4}, {:.4})", v[0], v[1], v[2]);
    let mut out = String::from("m = shape {\n");
    for a in 0..between(1.0, 5.0) as usize {
        let (mut at, turn) = ([between(-0.6, 0.6), between(-0.6, 0.6), between(0.0, 0.25)], between(0.0, 4.0) as usize);
        let dir = [[1.0, 0.0], [0.0, 1.0], [-1.0, 0.0], [0.0, -1.0]][turn];
        for k in 0..between(1.0, 5.0) as usize {
            let long = between(0.15, 0.4);
            let end = [at[0] + dir[0] * long, at[1] + dir[1] * long, at[2] + 0.05];
            let lo = [at[0].min(end[0]) - 0.025, at[1].min(end[1]) - 0.025, at[2]];
            let hi = [at[0].max(end[0]) + 0.025, at[1].max(end[1]) + 0.025, end[2]];
            out += &format!("  part a{a}_{k} = box({}, {})\n", p(lo), p(hi));
            let on = if k > 0 { format!(" on j{a}_{}", k - 1) } else { String::new() };
            if between(0.0, 1.0) < 0.75 {
                let about = match (between(0.0, 1.0) < 0.6, dir[0] != 0.0) {
                    (true, _) => [0.0, 0.0, 0.05],
                    (_, true) => [0.0, 0.05, 0.0],
                    _ => [0.05, 0.0, 0.0],
                };
                let pin = [at[0], at[1], at[2] + 0.025];
                let tip = [pin[0] + about[0], pin[1] + about[1], pin[2] + about[2]];
                let (lo, hi) = [(-90, 90), (0, 120), (-45, 45), (-150, 30), (-180, 180)][between(0.0, 5.0) as usize];
                out += &format!(
                    "  joint j{a}_{k} = hinge a{a}_{k}{on} to: (axis(segment({}, {}))) -> d{a}_{k}: angle in {lo}°..{hi}° rest: 0\n",
                    p(pin), p(tip)
                );
            } else {
                let way = between(0.1, 0.4);
                let to = [at[0] + dir[0] * way, at[1] + dir[1] * way, at[2]];
                out += &format!("  joint j{a}_{k} = slide a{a}_{k}{on} to: (segment({}, {})) -> d{a}_{k}: ratio in 0..1 rest: 0\n", p(at), p(to));
            }
            at = [end[0], end[1], at[2] + 0.055];
        }
    }
    for b in 0..between(0.0, 3.0) as usize {
        let (x, y) = (between(-0.7, 0.7), between(-0.7, 0.7));
        out += &format!("  part post{b} = box({}, {})\n", p([x - 0.04, y - 0.04, 0.0]), p([x + 0.04, y + 0.04, 0.4]));
    }
    out + "}\n"
}

fn clashes(src: &str, path: &str, base: &Path, search: u64) -> Vec<Clash> {
    let (resolver, shapes) = (Default::default(), Shapes::default());
    let clash_samples = ClashSamples { search, ..Default::default() };
    let t = Target {
        src, path, shape: None, values: "", base_dir: Some(base), resolver: &resolver, tier: Tier::Mechanism,
        opts: Options { clash_samples, ..Default::default() }, shapes: &shapes,
    };
    t.build(None).unwrap_or_else(|e| panic!("{path}: {e}")).1.clashes
}

/// The model with the params of `values`, and the DOFs with its joints.
fn posed(src: &str, path: &str, base: &Path, values: &[(String, f64)]) -> (AssetIR, HashMap<String, f64>) {
    let build = |values: &str| {
        let b = aitna_core::picks::open(src, path, None, values, Some(base), &Default::default()).map_err(|e| e.to_string()).unwrap();
        let (name, body) = aitna_core::ide::pick_shape(&b.program, path, None).unwrap();
        aitna_core::compile::compile_static_with_params(name, body, src, Some(path), &b.params, &b.program, Some(base), &b.resolver).unwrap()
    };
    let joints: BTreeSet<String> = build("").joints.iter().map(|j| j.id.clone()).collect();
    let params: serde_json::Map<_, _> = values.iter().filter(|v| !joints.contains(&v.0)).map(|(n, v)| (n.clone(), (*v).into())).collect();
    let ir = build(&serde_json::Value::Object(params).to_string());
    let mut dofs: HashMap<String, f64> = ir.joints.iter().map(|j| (j.id.clone(), j.rest)).collect();
    dofs.extend(values.iter().filter(|v| joints.contains(&v.0)).cloned());
    (ir, dofs)
}

/// The volume that the two parts of the clash share at its pose.
fn shared(src: &str, path: &str, base: &Path, c: &Clash) -> f64 {
    let (ir, dofs) = posed(src, path, base, &c.values);
    let owner: HashMap<String, String> = ir.parts.iter().filter_map(|p| Some((p.id.clone(), p.owner.clone()?))).collect();
    let worlds = rigmath::part_worlds(&aitna_core::anim::joints_of(&ir), &owner, &dofs);
    let [a, b] = c.parts.each_ref().map(|name| {
        let part = ir.parts.iter().find(|p| p.id.replace("::", "__") == *name).unwrap();
        let mut mesh = realize::realize_value(&part.geo).unwrap().unwrap();
        let w = worlds.get(&part.id).cloned().unwrap_or(Mat4::IDENT);
        mesh.transform(&w);
        mesh
    });
    let both = csg::boolean(&a, &b, "intersect").unwrap_or_else(|e| panic!("{path} {:?}: {e}", c.parts));
    both.map_or(0.0, |m| mass::solid(&m).map_or(0.0, |s| s.volume.abs()))
}

/// Hold the two laws for one program. The answer is how many pairs the search added.
fn hold(src: &str, path: &str, base: &Path) -> usize {
    let (found, sampled) = (clashes(src, path, base, 10_000), clashes(src, path, base, 0));
    let of = |v: &[Clash]| -> BTreeSet<[String; 2]> { v.iter().map(|c| c.parts.clone()).collect() };
    let (with, without) = (of(&found), of(&sampled));
    assert!(with.is_superset(&without), "{path}: the search lost {:?}", without.difference(&with));
    for c in found.iter().filter(|c| !without.contains(&c.parts)) {
        let v = shared(src, path, base, c);
        assert!(v > 0.0, "{path}: {:?} share no volume at {} (depth {})", c.parts, c.at, c.depth);
    }
    with.len() - without.len()
}

#[test]
fn a_clash_that_the_search_adds_is_true_on_random_machines() {
    let added: usize = (1..=60).map(|seed| hold(&machine(seed), "m.aitna", Path::new("."))).sum();
    // with no added pair the first law would say nothing
    assert!(added > 50, "the search added {added}");
}

#[test]
fn a_clash_that_the_search_adds_is_true_in_the_corpus() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../aitna/eval/programs");
    let added: usize = ["tower_crane", "escape_pod_hatch", "harbor_crane", "rangeset_probe"]
        .iter()
        .map(|name| {
            let path = root.join(format!("{name}.aitna"));
            hold(&std::fs::read_to_string(&path).unwrap(), &path.to_string_lossy(), &root)
        })
        .sum();
    assert!(added > 0);
}
