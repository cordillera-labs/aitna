//! From a PARAM to the numbers that it reaches: `slot = f(params)`.
//!
//! A slider changes a param. For many params the change reaches only numbers that a
//! viewer holds in memory: a colour, a uniform of a pattern shader ([`crate::shader`]),
//! or the rest value of a joint. This module gives those numbers as a PROGRAM over the
//! params, so a client writes them for each frame and compiles nothing.
//!
//! # How it works
//!
//! [`trace`] runs one compile with a TAPE. Each live param is a [`Num`] with a trace
//! mark, and each scalar operation of the evaluator on a marked number adds one
//! [`Node`] and marks its result. The compile itself is the ordinary one.
//!
//! The tape and the program are in [`crate::tape`], which the value layer writes on. This module
//! runs the compiles and compares them.
//!
//! **Refuse by default.** Any code that reads the f64 of a marked number, and that this
//! module does not know, makes each param below it LOST ([`Num::f`] and the
//! dereference do this). So a count, a condition, a size of a solid, an unknown head
//! and a `hash` refuse the param with no code here. The code that keeps a mark is the
//! code that says so: the scalar arithmetic, and [`out`] at the numbers of a material
//! and at the DOF of a joint.
//!
//! [`out`] gives an f64 to code that knows no mark: the JSON of a material, the lowering
//! to a shader. It gives each node its OWN bits (it moves the value by about 1e-11), so
//! [`node_of`] finds the node again from the bits. The lowering computes with [`mul`],
//! [`clamp`] and the other functions here. They are the plain operation when no tape
//! runs.
//!
//! **A second witness.** The f64 side has no type that refuses. So the caller
//! ([`Linker`]) compares the traced compile with the ordinary
//! one, and the client of the slots lowers each material again at other points. A
//! number that moves and has no node refuses its params.
//!
//! **A pick.** A param that picks a named number (`param x: ratio in <a, b>`) is a marked
//! number with the values of its options. A param that picks a `Vec3` is no value in the
//! program: the elaboration puts the option in the place of each read. So the trace reads a
//! second elaboration of the source, in which the pick stays OPEN
//! ([`crate::picks::leave_open`]), and the tape gives the three components to each read
//! ([`open_value`]). The components are three params of the program, `tint.0` to `tint.2`,
//! and one name for a caller: when one is lost, all are. A pick of a material, a solid or a
//! shape has no numbers, and it is never here.
//!
//! A program holds no name of a viewer, and any client of the core can evaluate it.

use serde_json::Value;

use crate::anim::PhaseArgs;
use crate::compile::{compile_static_with_params, sibling_shape, vectors};
use crate::exactnum::Num;
use crate::ir::AssetIR;
use crate::picks::{leave_open, Open};

pub use crate::tape::*;

// ------------------------------------------------------ the trace of an asset --

/// A traced compile that agrees with the ordinary one: what a client of the slots needs.
pub struct Traced {
    /// The asset at the point of the trace. Each number that a param reaches holds the
    /// bits that [`Tape::node_of`] knows.
    pub ir: AssetIR,
    pub tape: Tape,
    /// The params of the tape, in its order: `(name, value of the build, domain)`.
    pub params: Vec<Input>,
    /// `(joint, node of its rest)`, for each joint that a param moves.
    pub joints: Vec<(String, u32)>,
    /// The `Vec3` picks of the tape.
    pub picks: Vec<Pick>,
}

/// A `Vec3` pick that has a program. A component that differs between two options is the
/// param `name.c` of the tape.
#[derive(Clone, Debug)]
pub struct Pick {
    pub name: String,
    pub options: Vec<(String, [f64; 3])>,
}

/// One live param.
#[derive(Clone, Debug)]
pub struct Input {
    pub name: String,
    /// The value of the ordinary compile.
    pub value: f64,
    pub domain: [f64; 2],
    /// The param is a channel: the clock of a motion, and no slider.
    pub channel: bool,
    /// The values of a param that picks a number. It has no value between them.
    pub choices: Vec<f64>,
}

impl Input {
    /// A pick, or a component of one.
    pub fn picked(&self) -> bool {
        !self.choices.is_empty() || slider(&self.name) != self.name
    }

    /// The value at the place `u` of the domain, from 0 to 1.
    pub fn at(&self, u: f64) -> f64 {
        if self.choices.is_empty() {
            return self.domain[0] + (self.domain[1] - self.domain[0]) * u;
        }
        self.choices[((self.choices.len() as f64 * u) as usize).min(self.choices.len() - 1)]
    }
}

/// The search for the params that a program can follow. Each [`Linker::step`] is one
/// compile, so a caller that must not block does other work between two steps.
///
/// The first compile runs at the values of the build, and it removes each param that some
/// code reads as a plain number. The next ones run at ANOTHER point of the domain. A
/// number that differs between the two compiles must have a node, and the node must give
/// the value of the build.
#[derive(Default)]
pub struct Linker {
    live: Option<Vec<Input>>,
    /// How far the point of the trace is from the values of the build, or `None` for the
    /// first compile.
    reach: Option<f64>,
    refused: Vec<(String, String)>,
    done: Option<Traced>,
    /// The values of the build as a caller sets them, with the name of each option.
    values: String,
    open: Option<OpenPicks>,
    /// The guards of the first compile.
    guards: Program,
}

/// The open program, and the value of each option of its picks.
struct OpenPicks {
    program: Open,
    values: Vec<Vec<[Num; 3]>>,
}

/// The kinds whose value is a whole number, so a slider has no step between two of them.
const WHOLE_KINDS: [&str; 2] = ["count", "index"];

/// The params of `ir` that can have a program: a number with an interval or with choices.
fn inputs(a: &PhaseArgs<'_>, ir: &AssetIR) -> Vec<Input> {
    let empty = serde_json::Map::new();
    let metas = ir.params.as_object().unwrap_or(&empty);
    let (mut out, channels): (Vec<Input>, Vec<Input>) = (metas.iter())
        .filter_map(|(name, m)| {
            let is = |kinds: &[&str]| m["kind"].as_str().is_some_and(|k| kinds.contains(&k));
            let d = m["domain"].as_array()?;
            let d: Vec<f64> = d.iter().map(Value::as_f64).collect::<Option<_>>()?;
            let (domain, choices) = match m.get("choice_labels") {
                Some(_) if !is(&["bool"]) => (hull(d.iter().copied()), d),
                None if d.len() == 2 && !is(&WHOLE_KINDS) => ([d[0], d[1]], Vec::new()),
                _ => return None,
            };
            let value = a
                .params
                .get(name)
                .map(|n| n.f())
                .or_else(|| m["default"].as_f64())?;
            let channel = ir.channels.iter().any(|c| c.name == *name);
            (domain[0] < domain[1] && value.is_finite()).then(|| Input {
                name: name.clone(),
                value,
                domain,
                channel,
                choices,
            })
        })
        .partition(|i| !i.channel);
    // the sliders first, and the picks last: a mask holds `MAX_PARAMS` params
    out.extend(channels);
    let (mut out, picks): (Vec<Input>, Vec<Input>) = out.into_iter().partition(|i| !i.picked());
    out.extend(picks);
    out.truncate(MAX_PARAMS);
    out
}

fn hull(v: impl Iterator<Item = f64>) -> [f64; 2] {
    v.fold([f64::INFINITY, f64::NEG_INFINITY], |d, x| {
        [d[0].min(x), d[1].max(x)]
    })
}

/// The point of the next compile: the values of the build for the first one, and then another
/// value of each param that `guards` allows with the other params at the build. A pick whose
/// other options all change a count or a form has no such value, so it leaves `live`, and then
/// the answer is `None`.
fn far_point(
    live: &mut Vec<Input>,
    reach: Option<f64>,
    guards: &Program,
    refused: &mut Vec<(String, String)>,
) -> Option<Vec<(String, f64)>> {
    let Some(r) = reach else {
        return Some(live.iter().map(|i| (i.name.clone(), i.value)).collect());
    };
    let now: Vec<f64> = (guards.params.iter())
        .map(|n| {
            live.iter()
                .find(|i| i.name == *n)
                .map_or(f64::NAN, |i| i.value)
        })
        .collect();
    // a guard that reads a param that is gone says nothing here
    let known = guards.holding(&now);
    let allows = |i: &Input, v: f64| {
        let mut p = now.clone();
        if let Some(k) = guards.params.iter().position(|n| *n == i.name) {
            p[k] = v;
        }
        let then = guards.holding(&p);
        known.iter().zip(then).all(|(a, b)| !a || b)
    };
    let mut gone: Vec<String> = Vec::new();
    let mut point = Vec::new();
    for (k, i) in live.iter().enumerate() {
        // a place of its own for each param, away from the two ends
        let u = 0.1 + 0.8 * ((k + 1) as f64 * 0.618_033_988_749_894_9).fract();
        let v = if i.choices.is_empty() {
            let at = |r: f64| i.value + (i.at(u) - i.value) * r;
            let near = [r, r / 4.0, r / 16.0].into_iter().map(at);
            near.into_iter().find(|v| allows(i, *v)).unwrap_or(at(r))
        } else {
            // another option, and a second try takes one more
            let other: Vec<f64> = (i.choices.iter().copied())
                .filter(|v| *v != i.value && allows(i, *v))
                .collect();
            if other.is_empty() {
                gone.push(i.name.clone());
                continue;
            }
            other[((1.0 / r).log2() as usize / 2) % other.len()]
        };
        point.push((i.name.clone(), v));
    }
    if gone.is_empty() {
        return Some(point);
    }
    live.retain(|i| !gone.contains(&i.name));
    let why = "each other option changes a count or a form";
    refused.extend(gone.into_iter().map(|n| (n, why.to_string())));
    None
}

/// The open program of `a`, with an input for each component that differs between two
/// options. A pick with an option that reads a param of `live` is not open: its value has
/// a mark, and the options of a client are numbers.
fn open_picks(a: &PhaseArgs<'_>, values: &str, live: &mut Vec<Input>) -> Option<OpenPicks> {
    let mut skip = Vec::new();
    loop {
        let program = leave_open(a.src, a.shape, values, a.base_dir, a.resolver, &skip)?;
        let known = skip.len();
        let mut more = Vec::new();
        let read = option_values(a, &program, live, &mut more, &mut skip);
        if skip.len() == known {
            live.append(&mut more);
            return Some(OpenPicks {
                program,
                values: read,
            });
        }
    }
}

/// The value of each option of each pick of `program`. The inputs go to `more`, and the name
/// of a pick that must not be open goes to `skip`.
fn option_values(
    a: &PhaseArgs<'_>,
    program: &Open,
    live: &[Input],
    more: &mut Vec<Input>,
    skip: &mut Vec<String>,
) -> Vec<Vec<[Num; 3]>> {
    let at: Vec<(String, f64)> = live.iter().map(|i| (i.name.clone(), i.value)).collect();
    let mut all = Vec::new();
    for p in &program.picks {
        let exprs: Vec<_> = p.options.iter().map(|o| &o.1).collect();
        let read = |params: &crate::compile::Params| {
            vectors(
                a.shape,
                &program.program,
                a.base_dir,
                &program.resolver,
                params,
                &exprs,
            )
        };
        let (moves, tape) = trace(&at, |nums| {
            let mut params = a.params.clone();
            params.extend(at.iter().map(|(n, _)| n.clone()).zip(nums));
            read(&params).is_none_or(|v| v.iter().flatten().any(|n| n.mark() != 0))
        });
        // the exact values, as the build reads them
        let options = read(a.params).filter(|_| !moves && tape.lost().is_empty());
        let Some(options) = options else {
            skip.push(p.name.clone());
            continue;
        };
        let own: Vec<Input> = (0..3)
            .map(|c| Input {
                name: format!("{}.{c}", p.name),
                value: options[p.chosen][c].f(),
                domain: hull(options.iter().map(|o| o[c].f())),
                channel: false,
                choices: Vec::new(),
            })
            .filter(|i| i.domain[0] < i.domain[1] && i.domain.iter().all(|x| x.is_finite()))
            .collect();
        if own.is_empty() || live.len() + more.len() + own.len() > MAX_PARAMS {
            skip.push(p.name.clone());
        }
        more.extend(own);
        all.push(options);
    }
    all
}

impl OpenPicks {
    fn records(&self) -> Vec<Pick> {
        (self.program.picks.iter().zip(&self.values))
            .map(|(p, v)| Pick {
                name: p.name.clone(),
                options: (p.options.iter().zip(v))
                    .map(|((n, _), v)| (n.clone(), [v[0].f(), v[1].f(), v[2].f()]))
                    .collect(),
            })
            .collect()
    }
}

impl Linker {
    /// `values` holds the values of the build, as [`crate::picks::open`] reads them.
    pub fn new(values: &str) -> Linker {
        Linker {
            values: values.into(),
            ..Linker::default()
        }
    }

    /// The build does not compile in this form. Try again with no pick, when there is one.
    fn without_picks(&mut self, why: &str) -> bool {
        let live = self.live.get_or_insert_with(Vec::new);
        let all = live.len();
        for i in live.iter().filter(|i| i.picked()) {
            let name = slider(&i.name).to_string();
            if !self.refused.iter().any(|(n, _)| *n == name) {
                self.refused.push((name, why.into()));
            }
        }
        live.retain(|i| !i.picked());
        self.open = None;
        self.reach = None;
        live.len() < all && live.iter().any(|i| !i.channel)
    }

    /// Run one compile. `true` when there is another one to run. `ir` is the ordinary
    /// compile of `a`.
    pub fn step(&mut self, a: &PhaseArgs<'_>, ir: &AssetIR) -> bool {
        if self.done.is_some() {
            return false;
        }
        if self.live.is_none() {
            let mut live = inputs(a, ir);
            self.open = open_picks(a, &self.values, &mut live);
            let open = |n: &String| live.iter().any(|i| slider(&i.name) == *n);
            let metas = ir.params.as_object().into_iter().flatten();
            for (name, _) in metas.filter(|(n, m)| m["kind"] == "Vec3" && !open(n)) {
                self.refused.push((
                    name.clone(),
                    "a pick whose options are not all plain numbers here".into(),
                ));
            }
            self.live = Some(live);
        }
        let live = self.live.as_mut().expect("set above");
        if !live.iter().any(|i| slider(&i.name) != i.name) {
            self.open = None;
        }
        if live.iter().all(|i| i.channel) {
            return false;
        }
        let Some(point) = far_point(live, self.reach, &self.guards, &mut self.refused) else {
            // a pick is gone, so there can be nothing to follow
            return live.iter().any(|i| !i.channel);
        };
        let open = self.open.as_ref();
        let (traced, mut tape) = trace(&point, |nums| {
            let mut params = a.params.clone();
            let (program, resolver) = match open {
                Some(o) => (&o.program.program[..], &o.program.resolver),
                None => (a.program, a.resolver),
            };
            let body = open.map_or(Some(a.body), |_| sibling_shape(program, a.shape));
            let mut at: Vec<[Num; 3]> = (open.iter())
                .flat_map(|o| o.values.iter().zip(&o.program.picks))
                .map(|(v, p)| v[p.chosen].clone())
                .collect();
            for ((name, _), n) in point.iter().zip(nums) {
                match (name.split_once('.'), open) {
                    (Some((pick, c)), Some(o)) => {
                        let k = o
                            .program
                            .picks
                            .iter()
                            .position(|p| p.name == pick)
                            .expect("open");
                        at[k][c.parse::<usize>().expect("a component")] = n;
                    }
                    _ => {
                        params.insert(name.clone(), n);
                    }
                }
            }
            set_open(at);
            compile_static_with_params(
                a.shape,
                body.ok_or("the shape is not in the program")?,
                a.src,
                a.source,
                &params,
                program,
                a.base_dir,
                resolver,
            )
        });
        let agreed = traced.and_then(|t| {
            // At the first point the lost params are live too, and they make exact
            // numbers INEXACT, so the two compiles differ in their last bits.
            let joints = match self.reach {
                Some(_) => agree(&mut tape, live, ir, &t)?,
                None => moved(&mut tape, live, &t),
            };
            Ok((t, joints))
        });
        let (traced, joints) = match (agreed, self.reach) {
            (Ok(t), _) => t,
            // the far point can be outside what the asset can build
            (Err(_), Some(r)) if r > 0.05 => {
                self.reach = Some(r / 4.0);
                return true;
            }
            (Err(e), _) if live.iter().any(Input::picked) => return self.without_picks(&e),
            (Err(e), _) => {
                self.refused
                    .extend(live.drain(..).map(|i| (i.name, e.clone())));
                return false;
            }
        };
        let lost = tape.lost();
        if lost.is_empty() && self.reach.is_some() {
            self.done = Some(Traced {
                ir: traced,
                tape,
                params: std::mem::take(live),
                joints,
                picks: self
                    .open
                    .as_ref()
                    .map(OpenPicks::records)
                    .unwrap_or_default(),
            });
            return false;
        }
        live.retain(|i| !lost.iter().any(|(n, _)| n == slider(&i.name)));
        self.refused.extend(lost);
        if self.reach.is_none() {
            self.guards = tape.program(&[]);
            self.reach = Some(1.0);
        }
        live.iter().any(|i| !i.channel)
    }

    /// Trace again with the inputs `live`, and with no slider of `refused`: a pick can give a
    /// material another FORM, and the client of the slots then refuses each slider of it.
    pub fn again(&mut self, live: Vec<Input>, refused: Vec<(String, String)>) {
        let keeps = |i: &Input| !refused.iter().any(|(n, _)| n == slider(&i.name));
        self.live = Some(live.into_iter().filter(keeps).collect());
        self.refused.extend(refused);
    }

    /// The params that have no program, each with its reason.
    pub fn refused(&self) -> &[(String, String)] {
        &self.refused
    }

    pub fn take(&mut self) -> Option<Traced> {
        self.done.take()
    }
}

/// The node of each joint that a param moves. The table of a channel gives such a joint
/// its values, so a channel that nobody follows has a table that no program can renew.
fn moved(tape: &mut Tape, live: &[Input], t: &AssetIR) -> Vec<(String, u32)> {
    let mut out = Vec::new();
    for j in &t.joints {
        let Some(n) = tape.node_of(j.rest) else {
            continue;
        };
        let unknown = t.channels.iter().any(|c| {
            t.drivers.get(&c.name).is_some_and(|js| js.contains(&j.id))
                && !live.iter().any(|i| i.name == c.name)
        });
        if unknown {
            tape.refuse(n, "a joint that a channel also moves");
        }
        out.push((j.id.clone(), n));
    }
    out
}

/// Is the traced asset `t` the asset `ir` in all but the numbers that have a node? The
/// result is the node of each joint that moves. An `Err` is a difference that has none.
fn agree(
    tape: &mut Tape,
    live: &[Input],
    ir: &AssetIR,
    t: &AssetIR,
) -> Result<Vec<(String, u32)>, String> {
    let differ = |what: &str| format!("the {what} differ, and no program says how");
    if ir.parts != t.parts {
        return Err(differ("parts"));
    }
    if ir.anchors != t.anchors || ir.edges != t.edges || ir.skips != t.skips {
        return Err(differ("anchors or the edges"));
    }
    if ir.drivers != t.drivers || ir.channels != t.channels || ir.joints.len() != t.joints.len() {
        return Err(differ("channels"));
    }
    // `(node, the value of the ordinary compile)`
    let mut seen: Vec<(u32, f64)> = Vec::new();
    for (a, b) in ir.joints.iter().zip(&t.joints) {
        // the viewer poses a `travel` joint along its path, and reads no pivot
        let rides = a.kind == "travel";
        let same = a.id == b.id
            && a.kind == b.kind
            && a.parent == b.parent
            && a.part == b.part
            && a.domain == b.domain
            && a.path_pieces == b.path_pieces
            && (rides || (a.pivot == b.pivot && a.axis == b.axis));
        if !same {
            return Err(differ("joints"));
        }
        match tape.node_of(b.rest) {
            Some(n) => {
                seen.push((n, a.rest));
            }
            None if near(a.rest, b.rest) => {}
            None => return Err(differ("rests")),
        }
    }
    if ir.finishes.len() != t.finishes.len() {
        return Err(differ("finishes"));
    }
    for (a, b) in ir.finishes.iter().zip(&t.finishes) {
        numbers(tape, a, b, &mut seen).map_err(|()| differ("finishes"))?;
    }
    if !seen.is_empty() {
        let nodes: Vec<u32> = seen.iter().map(|s| s.0).collect();
        let at: Vec<f64> = live.iter().map(|i| i.value).collect();
        let program = Program {
            guards: Vec::new(),
            ..tape.program(&nodes)
        };
        let got = program
            .eval(&at)
            .ok_or("the program has no value at the values of the build")?;
        for ((node, want), got) in seen.iter().zip(got) {
            if !near(*want, got) {
                tape.refuse(*node, "the program does not give the number of the build");
            }
        }
    }
    Ok(moved(tape, live, t))
}

/// Walk two values of one shape. A number of `b` that has a node goes to `seen`, and each
/// other leaf must be equal.
fn numbers(tape: &Tape, a: &Value, b: &Value, seen: &mut Vec<(u32, f64)>) -> Result<(), ()> {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => {
            let (Some(x), Some(y)) = (x.as_f64(), y.as_f64()) else {
                return Err(());
            };
            match tape.node_of(y) {
                Some(n) => seen.push((n, x)),
                None if near(x, y) => {}
                None => return Err(()),
            }
            Ok(())
        }
        (Value::Array(x), Value::Array(y)) if x.len() == y.len() => x
            .iter()
            .zip(y)
            .try_for_each(|(x, y)| numbers(tape, x, y, seen)),
        (Value::Object(x), Value::Object(y)) if x.len() == y.len() => x
            .iter()
            .try_for_each(|(k, v)| numbers(tape, v, y.get(k).ok_or(())?, seen)),
        _ if a == b => Ok(()),
        _ => Err(()),
    }
}
