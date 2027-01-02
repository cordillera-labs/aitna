//! The LINK of a snapshot: which sliders reach only numbers that the viewport holds,
//! and the program that gives those numbers ([`aitna_core::link`]).
//!
//! The core gives a traced compile. This module lowers its materials with the lowering
//! of the snapshot ([`super::three`]), and it finds the node of each number that the
//! lowering writes. Then it lowers each material again at other points of the domain,
//! with no tape, and compares. So a step of the lowering that the tape does not know
//! makes a refusal, and never a wrong picture.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use aitna_core::finish::{mat_identity, Slot};
use aitna_core::ir::AssetIR;
use aitna_core::link::{self, near, slider, Input, Pick, Program, Tape, Traced};
use aitna_core::profile;
use aitna_core::texbake::TexRes;
use serde_json::{json, Value};

use super::three::{boxes_by_slot, shaders_of, shown_slots, ShaderSlot};
use super::{gltf_material, masks, MetricSets, PartOut, TexBank};

/// The version of the wire form. `ide/shared/slider-link.mjs` refuses another one.
const VERSION: u32 = 3;

/// A material as the viewport holds it: the record, the shader, and the numbers of its decals
/// ([`masks::rows`]).
struct Look {
    pbr: Value,
    marks: Value,
    shader: Option<ShaderSlot>,
    /// Has the slot a texture and no shader?
    raster: bool,
}

/// One number of a material.
#[derive(Clone, Debug)]
enum Place {
    /// The path in the glTF record.
    Pbr(Vec<Value>),
    /// `aitnaK[i][k]`.
    Constant(usize, usize),
    /// The row and the column of [`masks::rows`].
    Mark(usize, usize),
}

/// The bounds of each part that shows one slot.
type Boxes = Vec<([f64; 3], [f64; 3])>;

/// The scene of one asset, for many lowerings of its materials.
struct Scene<'a> {
    slots: Vec<&'a Slot>,
    boxes: HashMap<String, Boxes>,
    base_dir: Option<&'a Path>,
    shaders: bool,
}

impl Scene<'_> {
    /// The materials with the records `defs`, by slot name, and the UV sets that they read.
    fn looks(&self, defs: &HashMap<String, Value>) -> (Vec<(String, Look)>, Vec<super::UvSet>) {
        self.looks_of(&self.slots, defs)
    }

    fn looks_of(
        &self,
        slots: &[&Slot],
        defs: &HashMap<String, Value>,
    ) -> (Vec<(String, Look)>, Vec<super::UvSet>) {
        let slots: Vec<Slot> = (slots.iter())
            .map(|s| {
                let mut slot = match defs.get(&s.mid) {
                    Some(d) => s.with_material(d, self.base_dir),
                    None => (*s).clone(),
                };
                for d in &mut slot.decal {
                    if let Some(m) = defs.get(&d.mid) {
                        *d = d.with_material(m);
                    }
                }
                slot
            })
            .collect();
        let mut sets = MetricSets::default();
        let mut shaders = if self.shaders {
            let boxes = |name: &str| self.boxes[name].clone();
            shaders_of(&slots, &boxes, self.base_dir, &mut sets)
        } else {
            HashMap::new()
        };
        let tiles = sets.tiles.clone();
        let looks = slots
            .into_iter()
            .map(|mut slot| {
                // a texture of one value is a number in the record (wear of weight 0)
                super::settle_host(&mut slot, self.base_dir);
                let raster = !slot.tex.is_empty();
                slot.tex.clear();
                slot.flow = None;
                let marks = match masks::split(&slot) {
                    true => masks::rows(&slot, self.base_dir),
                    false => Value::Null,
                };
                slot.decal.clear();
                let (mut bank, mut bin, mut views) = Default::default();
                let bank: &mut TexBank = &mut bank;
                let mut pbr = gltf_material(
                    &slot,
                    bank,
                    &mut bin,
                    &mut views,
                    self.base_dir,
                    &profile::GENERIC,
                    TexRes::Auto,
                    &mut sets,
                    None,
                    1.0,
                );
                if let Some(m) = pbr.as_object_mut() {
                    m.remove("extras");
                }
                let shader = shaders.remove(&slot.name);
                let raster = raster && shader.is_none();
                (
                    slot.name,
                    Look {
                        pbr,
                        marks,
                        shader,
                        raster,
                    },
                )
            })
            .collect();
        (looks, tiles)
    }
}

/// Each `MaterialDef` of an asset by its identity token. `None` for a token with two
/// different records: the finish pass takes the first one, and this module does not say
/// which one that is.
fn defs_of(ir: &AssetIR) -> HashMap<String, Option<Value>> {
    let mut out: HashMap<String, Option<Value>> = HashMap::new();
    for fin in &ir.finishes {
        let cycle = fin
            .get("cycle")
            .and_then(Value::as_array)
            .into_iter()
            .flatten();
        for m in fin
            .get("material")
            .into_iter()
            .chain(cycle)
            .filter(|m| !m.is_null())
        {
            out.entry(mat_identity(m))
                .and_modify(|d| {
                    if d.as_ref() != Some(m) {
                        *d = None;
                    }
                })
                .or_insert_with(|| Some(m.clone()));
        }
    }
    out
}

/// The nodes that a record holds.
fn nodes_in(tape: &Tape, v: &Value, out: &mut Vec<u32>) {
    match v {
        Value::Number(n) => out.extend(n.as_f64().and_then(|x| tape.node_of(x))),
        Value::Array(a) => a.iter().for_each(|v| nodes_in(tape, v, out)),
        Value::Object(o) => o.values().for_each(|v| nodes_in(tape, v, out)),
        _ => {}
    }
}

/// Replace each number of `v` that has a node by the value of that node.
fn at_point(tape: &Tape, v: &mut Value, values: &HashMap<u32, f64>) {
    match v {
        Value::Number(n) => {
            if let Some(t) = n.as_f64().and_then(|x| tape.node_of(x)) {
                *v = json!(values[&t]);
            }
        }
        Value::Array(a) => a.iter_mut().for_each(|v| at_point(tape, v, values)),
        Value::Object(o) => o.values_mut().for_each(|v| at_point(tape, v, values)),
        _ => {}
    }
}

/// Call `f` with the path and the value of each number of a record.
fn each_number(v: &Value, path: &mut Vec<Value>, f: &mut dyn FnMut(&[Value], f64)) {
    match v {
        Value::Number(n) => f(path, n.as_f64().unwrap_or(f64::NAN)),
        Value::Array(a) => {
            for (i, v) in a.iter().enumerate() {
                path.push(json!(i));
                each_number(v, path, f);
                path.pop();
            }
        }
        Value::Object(o) => {
            for (k, v) in o {
                path.push(json!(k));
                each_number(v, path, f);
                path.pop();
            }
        }
        _ => {}
    }
}

/// Every number of a material, in one order for each lowering of it.
fn all_numbers(look: &Look) -> Vec<f64> {
    let mut out = Vec::new();
    each_number(&look.pbr, &mut Vec::new(), &mut |_, x| out.push(x));
    if let Some(s) = &look.shader {
        out.extend(s.low.constants.iter().flatten().map(|x| f64::from(*x)));
    }
    each_number(&look.marks, &mut Vec::new(), &mut |_, x| out.push(x));
    out
}

/// Do two lowerings of one material differ in their numbers only?
fn same_form(a: &Look, b: &Look) -> bool {
    fn form(a: &Value, b: &Value) -> bool {
        match (a, b) {
            (Value::Number(_), Value::Number(_)) => true,
            (Value::Array(x), Value::Array(y)) => {
                x.len() == y.len() && x.iter().zip(y).all(|(x, y)| form(x, y))
            }
            (Value::Object(x), Value::Object(y)) => {
                x.len() == y.len() && x.iter().all(|(k, x)| y.get(k).is_some_and(|y| form(x, y)))
            }
            _ => a == b,
        }
    }
    let shader = match (&a.shader, &b.shader) {
        (None, None) => true,
        (Some(x), Some(y)) => {
            x.low.glsl == y.low.glsl && x.low.inputs == y.low.inputs && x.channels == y.channels
        }
        _ => false,
    };
    shader && form(&a.pbr, &b.pbr) && form(&a.marks, &b.marks)
}

/// Equal to a float32, which is what the viewport holds.
fn same_f32(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-6 * a.abs().max(b.abs()).max(1e-3)
}

/// The points where a lowering must agree with the program: the ends and two places of
/// each param with the other values of the build, each option of each pick, and then some
/// points where all move. The index names the one param that moves, or one component of
/// the pick. A pick has no value between its options, so no point is there.
fn probes(params: &[Input], picks: &[Pick]) -> Vec<(Option<usize>, Vec<f64>)> {
    let base: Vec<f64> = params.iter().map(|i| i.value).collect();
    let mut out = vec![(None, base.clone())];
    let set = |p: &mut Vec<f64>, pick: &Pick, value: &[f64; 3]| {
        let mut own = None;
        for (c, x) in value.iter().enumerate() {
            let name = format!("{}.{c}", pick.name);
            if let Some(k) = params.iter().position(|i| i.name == name) {
                p[k] = *x;
                own = Some(k);
            }
        }
        own
    };
    let numbers = params.iter().enumerate();
    for (k, i) in numbers.filter(|(_, i)| slider(&i.name) == i.name) {
        for u in [0.0, 0.29, 0.71, 1.0] {
            let mut p = base.clone();
            p[k] = i.at(u);
            out.push((Some(k), p));
        }
    }
    for (pick, (_, value)) in picks
        .iter()
        .flat_map(|p| p.options.iter().map(move |o| (p, o)))
    {
        let mut p = base.clone();
        out.extend(set(&mut p, pick, value).map(|k| (Some(k), p)));
    }
    for s in 1..=4 {
        let u = |k: usize| ((k * 4 + s) as f64 * 0.754_877_666_246_692_7).fract();
        let mut all: Vec<f64> = (params.iter().enumerate())
            .map(|(k, i)| i.at(u(k)))
            .collect();
        for (k, pick) in picks.iter().enumerate() {
            set(
                &mut all,
                pick,
                &pick.options[(s + k) % pick.options.len()].1,
            );
        }
        out.push((None, all));
    }
    out
}

/// The picks that must go before the other sliders can have a program, with the reasons, and
/// the inputs of the trace.
pub(super) type Again = (Vec<Input>, Vec<(String, String)>);

/// The link of a build: its wire form, or `None` when no slider has one. Each slider that
/// this module refuses goes to `refused`, with the reason. An `Err` asks for another trace
/// ([`link::Linker::again`]): a pick took another slider with it.
pub(super) fn build(
    traced: Traced,
    ir: &AssetIR,
    parts: &[PartOut],
    base_dir: Option<&Path>,
    shaders: bool,
    refused: &mut Vec<(String, String)>,
) -> Result<Option<Value>, Again> {
    let Traced {
        ir: far,
        mut tape,
        params,
        joints,
        picks,
    } = traced;
    let slots = shown_slots(parts);
    let scene = Scene {
        slots,
        boxes: boxes_by_slot(parts),
        base_dir,
        shaders,
    };

    // ---- the records with a node, and those that this module cannot follow
    let defs = defs_of(&far);
    let mut moving: HashMap<String, Value> = HashMap::new();
    let mut nodes: HashMap<String, Vec<u32>> = HashMap::new();
    for (mid, def) in &defs {
        let mut found = Vec::new();
        match def {
            Some(d) => nodes_in(&tape, d, &mut found),
            None => (far.finishes.iter()).for_each(|f| nodes_in(&tape, f, &mut found)),
        }
        if found.is_empty() {
            continue;
        }
        let decal =
            |s: &Slot| s.decal.iter().any(|d| d.mid == *mid) || s.clear.iter().any(|m| m == mid);
        let mut shown = (scene.slots.iter())
            .filter(|s| s.mid == *mid || decal(s))
            .peekable();
        if shown.peek().is_none() {
            continue; // no triangle has this material
        }
        // a trace that travels is a raster, and so is each decal that is no mask, with its host
        let baked = shown.any(|s| s.flow.is_some() || !(s.decal.is_empty() || masks::split(s)));
        if def.is_none() || baked {
            for n in found {
                tape.refuse(n, "a material that the viewport shows as a raster");
            }
            continue;
        }
        // a decal is a mask, but its own textures are rasters, and `alpha:` is in the mask
        if let Some(d) = def
            .as_ref()
            .filter(|_| scene.slots.iter().any(|s| decal(s)))
        {
            let mut inside = Vec::new();
            for v in ["base_colour", "metallic", "roughness", "emission", "normal"].map(|k| &d[k]) {
                if v.is_object() {
                    nodes_in(&tape, v, &mut inside);
                }
            }
            nodes_in(&tape, &d["alpha"], &mut inside);
            for n in inside {
                tape.refuse(
                    n,
                    "the cover or a texture of a decal, which the viewport shows as a raster",
                );
            }
        }
        moving.insert(mid.clone(), def.clone().expect("checked"));
        nodes.insert(mid.clone(), found);
    }

    // the place of a decal is in its mask, and no number of the viewport gives it
    for (key, v) in (far.finishes.iter()).flat_map(|f| f.as_object().into_iter().flatten()) {
        if key != "material" && key != "cycle" {
            let mut found = Vec::new();
            nodes_in(&tape, v, &mut found);
            for n in found {
                tape.refuse(n, "the place of a finish");
            }
        }
    }

    // ---- the lowering of the build, and of the traced compile
    let own: HashMap<String, Value> = (defs_of(ir).into_iter())
        .filter(|(mid, _)| moving.contains_key(mid))
        .filter_map(|(mid, d)| Some((mid, d?)))
        .collect();
    let (shown, shown_tiles) = scene.looks(&HashMap::new());
    let (rebuilt, _) = scene.looks(&own);
    let ((marked, tiles), mut tape) = link::resume(tape, || scene.looks(&moving));
    // the materials of each slot that move: its own and those of its decals
    let mids: Vec<Vec<&str>> = (scene.slots.iter())
        .map(|s| {
            let all = std::iter::once(s.mid.as_str()).chain(masks::materials(s));
            all.filter(|m| moving.contains_key(*m)).collect()
        })
        .collect();
    let refuse = |tape: &mut Tape, mids: &[&str], why: &str| {
        for n in mids.iter().flat_map(|m| &nodes[*m]) {
            tape.refuse(*n, why);
        }
    };
    if tiles != shown_tiles {
        // a tile length is in the UV of the vertices
        for mids in &mids {
            refuse(
                &mut tape,
                mids,
                "the length of a tile, which is in the mesh",
            );
        }
    }
    let mut places: Vec<(usize, Place, u32)> = Vec::new();
    for (k, ((_, a), (_, b))) in shown.iter().zip(&marked).enumerate() {
        if mids[k].is_empty() {
            continue;
        }
        let own = mids[k].contains(&scene.slots[k].mid.as_str());
        let raster = own && a.raster;
        let same = same_form(a, b)
            && (all_numbers(a).iter().zip(all_numbers(&rebuilt[k].1))).all(|(x, y)| near(*x, y));
        if raster || !same {
            refuse(
                &mut tape,
                &mids[k],
                "a material that the viewport shows as a raster",
            );
            continue;
        }
        each_number(&b.pbr, &mut Vec::new(), &mut |path, x| {
            if let Some(n) = tape.node_of(x) {
                places.push((k, Place::Pbr(path.to_vec()), n));
            }
        });
        for (i, row) in b.shader.iter().flat_map(|s| s.low.nodes.iter().enumerate()) {
            for (j, n) in row.iter().enumerate().filter(|(_, n)| **n != 0) {
                places.push((k, Place::Constant(i, j), *n));
            }
        }
    }

    for (k, (_, b)) in marked.iter().enumerate() {
        let row = |i: usize| b.marks.get(i).and_then(Value::as_array);
        for (i, row) in (0..).map_while(|i| Some((i, row(i)?))) {
            for (j, x) in row.iter().enumerate() {
                if let Some(n) = x.as_f64().and_then(|x| tape.node_of(x)) {
                    places.push((k, Place::Mark(i, j), n));
                }
            }
        }
    }

    // ---- the second witness: the lowering at other points
    let outputs: Vec<u32> = places.iter().map(|p| p.2).collect();
    let program = tape.program(&outputs);
    let mut read: Vec<u32> = nodes.values().flatten().copied().collect();
    read.sort_unstable();
    read.dedup();
    let records = Program {
        guards: Vec::new(),
        ..tape.program(&read)
    };
    const WRONG: &str = "a number of a material that the program does not give";
    // A slot whose record stays has the look that it had. A tile has a place in one list for
    // all slots, so then each slot goes in.
    let asked: Vec<usize> = (0..scene.slots.len())
        .filter(|k| !shown_tiles.is_empty() || !mids[*k].is_empty())
        .collect();
    let ask: Vec<&Slot> = asked.iter().map(|k| scene.slots[*k]).collect();
    let mut wrong: HashSet<usize> = HashSet::new();
    let mut held = 0;
    for (one, mut point) in probes(&params, &picks) {
        for (k, i) in params.iter().enumerate().filter(|_| one.is_none()) {
            if wrong
                .iter()
                .any(|w| slider(&params[*w].name) == slider(&i.name))
            {
                point[k] = i.value;
            }
        }
        let (Some(want), Some(values)) = (program.eval(&point), records.eval(&point)) else {
            continue; // the client asks for a build here
        };
        held += 1;
        let values = read.iter().copied().zip(values).collect();
        let mut defs = moving.clone();
        defs.values_mut().for_each(|d| at_point(&tape, d, &values));
        let (looks, _) = scene.looks_of(&ask, &defs);
        let look_of = |k: usize| &looks[asked.iter().position(|a| *a == k).expect("asked")].1;
        let mut given: HashMap<usize, HashMap<usize, f64>> = HashMap::new();
        for ((k, place, _), v) in places.iter().zip(want) {
            given
                .entry(*k)
                .or_default()
                .insert(position(look_of(*k), place), v);
        }
        for k in 0..scene.slots.len() {
            if mids[k].is_empty() {
                continue;
            }
            let look = look_of(k);
            let none = HashMap::new();
            let given = given.get(&k).unwrap_or(&none);
            let right = same_form(look, &shown[k].1)
                && (all_numbers(look).iter().zip(all_numbers(&shown[k].1)))
                    .enumerate()
                    .all(|(i, (x, still))| same_f32(*x, *given.get(&i).unwrap_or(&still)));
            match one {
                _ if right => {}
                Some(p) => {
                    tape.refuse_param(&params[p].name, WRONG);
                    wrong.insert(p);
                }
                None => refuse(&mut tape, &mids[k], WRONG),
            }
        }
    }
    let picked = |name: &str| params.iter().any(|i| i.picked() && slider(&i.name) == name);
    let (mut guilty, others): (Vec<_>, Vec<_>) =
        tape.lost().into_iter().partition(|(n, _)| picked(n));
    let now: Vec<f64> = params.iter().map(|i| i.value).collect();
    if program.eval(&now).is_none() {
        // the trace is at another option, and a guard holds there and not here
        const OTHER: &str = "a pick whose options give a material another form";
        let all = params
            .iter()
            .filter(|i| i.picked())
            .map(|i| slider(&i.name).to_string());
        guilty = all.map(|n| (n, OTHER.to_string())).collect();
        guilty.dedup();
    } else if others.is_empty() {
        guilty.clear();
    }
    if !guilty.is_empty() {
        return Err((params, guilty));
    }
    if held == 0 {
        return Ok(None);
    }

    // ---- the wire form
    refused.extend(tape.lost());
    let lost: HashSet<String> = tape.lost().into_iter().map(|(n, _)| n).collect();
    // the components of a pick are one slider, and they stand together
    let mut sliders: Vec<&str> = (params.iter())
        .filter(|i| !i.channel && !lost.contains(slider(&i.name)))
        .map(|i| slider(&i.name))
        .collect();
    sliders.dedup();
    if sliders.is_empty() {
        return Ok(None);
    }
    let reached = |n: u32| (tape.params_of(n).iter()).any(|p| !lost.contains(slider(p)));
    let places: Vec<_> = places.into_iter().filter(|(_, _, n)| reached(*n)).collect();
    let joints: Vec<_> = joints.into_iter().filter(|(_, n)| reached(*n)).collect();
    let outputs: Vec<u32> = (joints.iter().map(|j| j.1))
        .chain(places.iter().map(|p| p.2))
        .collect();
    let mut materials = serde_json::Map::new();
    for (i, (k, place, _)) in places.iter().enumerate() {
        let rec = materials
            .entry(shown[*k].0.clone())
            .or_insert_with(|| json!({ "pbr": [], "constants": [], "marks": [] }));
        let out = joints.len() + i;
        let (list, item) = match place {
            Place::Pbr(path) => ("pbr", json!([path, out])),
            Place::Constant(i, j) => ("constants", json!([i, j, out])),
            Place::Mark(i, j) => ("marks", json!([i, j, out])),
        };
        rec[list].as_array_mut().expect("a list").push(item);
    }
    let channels = |baked: bool| -> Vec<&str> {
        (params
            .iter()
            .filter(|i| i.channel && lost.contains(&i.name) == baked))
        .map(|i| i.name.as_str())
        .collect()
    };
    // the client sets a pick to the name of an option, and `tint.0` is its first number
    let picks: serde_json::Map<String, Value> = (picks.into_iter())
        .filter(|p| sliders.contains(&p.name.as_str()))
        .map(|p| {
            (
                p.name,
                p.options.into_iter().map(|(n, v)| (n, json!(v))).collect(),
            )
        })
        .collect();
    Ok(Some(json!({
        "version": VERSION,
        "sliders": sliders,
        "values": params.iter().map(|i| i.value).collect::<Vec<f64>>(),
        "channels": channels(false),
        "picks": picks,
        // these change a raster too, so they need a build, and the program still reads them
        "baked": channels(true),
        "program": tape.program(&outputs).to_json(),
        "joints": joints.iter().map(|j| &j.0).collect::<Vec<_>>(),
        "materials": materials,
    })))
}

/// The position of `place` in [`all_numbers`].
fn position(look: &Look, place: &Place) -> usize {
    let (mut n, mut at) = (0, None);
    each_number(&look.pbr, &mut Vec::new(), &mut |path, _| {
        if matches!(place, Place::Pbr(p) if p == path) {
            at = Some(n);
        }
        n += 1;
    });
    let constants = look.shader.as_ref().map_or(0, |s| s.low.constants.len());
    match place {
        Place::Constant(i, j) => n + 4 * i + j,
        Place::Mark(i, j) => n + 4 * (constants + i) + j,
        Place::Pbr(_) => at.unwrap_or(usize::MAX),
    }
}
