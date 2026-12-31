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

use std::cell::{Cell, RefCell};
use std::collections::HashMap;

use serde_json::{json, Value};

use crate::anim::PhaseArgs;
use crate::compile::{compile_static_with_params, sibling_shape, vectors};
use crate::eval::Val;
use crate::exactnum::{Num, NumVec};
use crate::ir::AssetIR;
use crate::picks::{leave_open, open_index, Open};

/// The operations of a program, with the names of the wire form.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Op {
    Const,
    Param,
    Add,
    Sub,
    Mul,
    Div,
    Neg,
    Abs,
    Min,
    Max,
    Floor,
    Ceil,
    /// The remainder with the sign of the divisor, as `mod` of the language.
    Mod,
    Sqrt,
    Sin,
    Cos,
    Tan,
    Asin,
    Acos,
    Atan,
    Atan2,
    /// The mean of `smoothstep(a, b, ·)` over a table of luminances.
    MeanStep,
    /// The mean of `clamp(·, a, b)` over a table of luminances.
    MeanClamp,
}

impl Op {
    #[rustfmt::skip]
    const ALL: [Op; 23] = [
        Op::Const, Op::Param, Op::Add, Op::Sub, Op::Mul, Op::Div, Op::Neg, Op::Abs, Op::Min,
        Op::Max, Op::Floor, Op::Ceil, Op::Mod, Op::Sqrt, Op::Sin, Op::Cos, Op::Tan, Op::Asin,
        Op::Acos, Op::Atan, Op::Atan2, Op::MeanStep, Op::MeanClamp,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Op::Const => "const",
            Op::Param => "param",
            Op::Add => "add",
            Op::Sub => "sub",
            Op::Mul => "mul",
            Op::Div => "div",
            Op::Neg => "neg",
            Op::Abs => "abs",
            Op::Min => "min",
            Op::Max => "max",
            Op::Floor => "floor",
            Op::Ceil => "ceil",
            Op::Mod => "mod",
            Op::Sqrt => "sqrt",
            Op::Sin => "sin",
            Op::Cos => "cos",
            Op::Tan => "tan",
            Op::Asin => "asin",
            Op::Acos => "acos",
            Op::Atan => "atan",
            Op::Atan2 => "atan2",
            Op::MeanStep => "mean_step",
            Op::MeanClamp => "mean_clamp",
        }
    }

    fn apply(self, a: f64, b: f64, table: &[f64]) -> f64 {
        match self {
            Op::Const | Op::Param => a,
            Op::Add => a + b,
            Op::Sub => a - b,
            Op::Mul => a * b,
            Op::Div => a / b,
            Op::Neg => -a,
            Op::Abs => a.abs(),
            Op::Min => {
                if b < a {
                    b
                } else {
                    a
                }
            }
            Op::Max => {
                if b > a {
                    b
                } else {
                    a
                }
            }
            Op::Floor => a.floor(),
            Op::Ceil => a.ceil(),
            Op::Mod => {
                let m = a % b;
                if m != 0.0 && (b < 0.0) != (m < 0.0) {
                    m + b
                } else {
                    m
                }
            }
            Op::Sqrt => a.sqrt(),
            Op::Sin => libm::sin(a),
            Op::Cos => libm::cos(a),
            Op::Tan => libm::tan(a),
            Op::Asin => libm::asin(a),
            Op::Acos => libm::acos(a),
            Op::Atan => libm::atan(a),
            Op::Atan2 => libm::atan2(a, b),
            Op::MeanStep => {
                let f = |l: f64| {
                    let t = ((l - a) / (b - a)).clamp(0.0, 1.0);
                    t * t * (3.0 - 2.0 * t)
                };
                table.iter().map(|l| f(*l)).sum::<f64>() / table.len() as f64
            }
            Op::MeanClamp => {
                table.iter().map(|l| l.max(a).min(b)).sum::<f64>() / table.len() as f64
            }
        }
    }
}

/// One operation. `a` and `b` are the marks of its operands. `Param` holds the index of
/// its param in `a`, and a mean holds the index of its table in `table`.
#[derive(Clone, Debug)]
struct Node {
    op: Op,
    a: u32,
    b: u32,
    table: u32,
    /// The value at the point of the trace.
    v: f64,
    /// The params below it, one bit each.
    mask: u64,
}

/// The most params of one trace: the bits of a mask.
pub const MAX_PARAMS: usize = 64;

/// The most nodes of one tape. A larger one refuses every param that is still live.
const MAX_NODES: usize = 4_000_000;

/// The record of one traced compile.
pub struct Tape {
    names: Vec<String>,
    /// The mark of `nodes[0]`. No two tapes share a mark, so a kept value of an older
    /// compile never names a node of this one.
    base: u32,
    nodes: Vec<Node>,
    /// The node of each operation that the tape already holds.
    known: HashMap<(Op, u32, u32, u64), u32>,
    /// The mark of each f64 that [`out`] gave.
    bits: HashMap<u64, u32>,
    /// The bits that [`out`] gave for each mark.
    given: HashMap<u32, u64>,
    tables: Vec<Vec<f64>>,
    guards: Vec<Guard>,
    lost: u64,
    /// No param gets lost ([`trace_all`]).
    keeps: bool,
    /// The code that lost each param, for a message.
    why: HashMap<usize, String>,
    /// The value of each open pick ([`open_value`]).
    open: Vec<[Num; 3]>,
}

/// The name of the slider that sets a param of a program: `tint.0` is a component of `tint`.
pub fn slider(param: &str) -> &str {
    param.split_once('.').map_or(param, |(name, _)| name)
}

/// A decision of the lowering: the program holds while `node > at` answers `holds`.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Guard {
    node: u32,
    at: f64,
    holds: bool,
}

thread_local! {
    static TAPE: RefCell<Option<Tape>> = const { RefCell::new(None) };
    static ACTIVE: Cell<bool> = const { Cell::new(false) };
    static NEXT: Cell<u32> = const { Cell::new(1) };
}

/// Run `f` with a tape. `params` holds the name and the value of each live param, and
/// `f` gets them as marked numbers in the same order.
pub fn trace<T>(params: &[(String, f64)], f: impl FnOnce(Vec<Num>) -> T) -> (T, Tape) {
    trace_with(params, false, f)
}

/// [`trace`] with no refusal: a param that some code reads as a plain number stays live. The
/// program of a node that comes after such a read can be WRONG. So the caller compares each
/// program with compiles that have no trace.
pub fn trace_all<T>(params: &[(String, f64)], f: impl FnOnce(Vec<Num>) -> T) -> (T, Tape) {
    trace_with(params, true, f)
}

fn trace_with<T>(
    params: &[(String, f64)],
    keeps: bool,
    f: impl FnOnce(Vec<Num>) -> T,
) -> (T, Tape) {
    assert!(
        params.len() <= MAX_PARAMS,
        "a trace holds {MAX_PARAMS} params"
    );
    let mut tape = Tape {
        names: params.iter().map(|(n, _)| n.clone()).collect(),
        base: NEXT.with(Cell::get),
        nodes: Vec::new(),
        known: HashMap::new(),
        bits: HashMap::new(),
        given: HashMap::new(),
        tables: Vec::new(),
        guards: Vec::new(),
        lost: 0,
        keeps,
        why: HashMap::new(),
        open: Vec::new(),
    };
    let nums = (params.iter().enumerate())
        .map(|(i, (_, v))| {
            let t = tape.push(Node {
                op: Op::Param,
                a: i as u32,
                b: 0,
                table: 0,
                v: *v,
                mask: 1 << i,
            });
            Num::marked(*v, t)
        })
        .collect();
    resume(tape, || f(nums))
}

/// Continue a trace that [`trace`] closed: the lowering of what the compile gave.
pub fn resume<T>(tape: Tape, f: impl FnOnce() -> T) -> (T, Tape) {
    /// Stops the tape on a panic too.
    struct Stop;
    impl Drop for Stop {
        fn drop(&mut self) {
            ACTIVE.with(|a| a.set(false));
            TAPE.with(|t| t.borrow_mut().take());
        }
    }
    let stop = Stop;
    TAPE.with(|t| *t.borrow_mut() = Some(tape));
    ACTIVE.with(|a| a.set(true));
    let out = f();
    let tape = TAPE
        .with(|t| t.borrow_mut().take())
        .expect("the tape of this trace");
    NEXT.with(|n| n.set(n.get().max(tape.base + tape.nodes.len() as u32)));
    drop(stop);
    (out, tape)
}

/// The value of a name that only an open program holds ([`crate::picks::Open`]).
pub(crate) fn open_value(name: &str) -> Option<Val> {
    let k = open_index(name)?;
    with(|t| Some(Val::Vec(NumVec::from_nums(t.open.get(k)?.to_vec())))).flatten()
}

fn with<T>(f: impl FnOnce(&mut Tape) -> T) -> Option<T> {
    TAPE.with(|t| t.borrow_mut().as_mut().map(f))
}

impl Tape {
    fn at(&self, t: u32) -> &Node {
        &self.nodes[(t - self.base) as usize]
    }

    fn push(&mut self, n: Node) -> u32 {
        let key = (
            n.op,
            n.a,
            n.b,
            if n.op == Op::Const {
                n.v.to_bits()
            } else {
                n.table as u64
            },
        );
        if let Some(t) = self.known.get(&key) {
            return *t;
        }
        let t = self.base + self.nodes.len() as u32;
        self.nodes.push(n);
        self.known.insert(key, t);
        t
    }

    fn constant(&mut self, v: f64) -> u32 {
        self.push(Node {
            op: Op::Const,
            a: 0,
            b: 0,
            table: 0,
            v,
            mask: 0,
        })
    }

    /// Does a param that is still live reach the mark `t`?
    fn live(&self, t: u32) -> bool {
        t != 0 && self.at(t).mask & !self.lost != 0
    }

    fn is(&self, t: u32, v: f64) -> bool {
        let n = self.at(t);
        n.op == Op::Const && n.v == v
    }

    /// The mark of `op` on two operands, a mark (0 is none) and a value each. 0 when no
    /// live param reaches it, or when the result is a constant.
    fn apply(&mut self, op: Op, a: (u32, f64), b: Option<(u32, f64)>, table: u32, v: f64) -> u32 {
        let bt = b.map_or(0, |b| b.0);
        if !self.live(a.0) && !self.live(bt) {
            return 0;
        }
        if self.nodes.len() > if self.keeps { MAX_NODES / 8 } else { MAX_NODES } {
            self.lose(a.0, "the tape is full");
            self.lose(bt, "the tape is full");
            return 0;
        }
        let at = if a.0 == 0 { self.constant(a.1) } else { a.0 };
        let bt = match b {
            None => 0,
            Some((0, v)) => self.constant(v),
            Some((t, _)) => t,
        };
        let mask = self.at(at).mask | if bt == 0 { 0 } else { self.at(bt).mask };
        if bt != 0 {
            match op {
                Op::Mul if self.is(bt, 1.0) => return at,
                Op::Mul if self.is(at, 1.0) => return bt,
                Op::Mul if self.is(at, 0.0) || self.is(bt, 0.0) => return 0,
                Op::Add | Op::Sub if self.is(bt, 0.0) => return at,
                Op::Add if self.is(at, 0.0) => return bt,
                Op::Div if self.is(bt, 1.0) => return at,
                _ => {}
            }
        }
        self.push(Node {
            op,
            a: at,
            b: bt,
            table,
            v,
            mask,
        })
    }

    fn lose(&mut self, t: u32, why: &str) {
        if t == 0 || self.keeps {
            return;
        }
        self.lose_all(self.at(t).mask, why);
    }

    /// Lose the params of `mask`, and each param that has a slider with one of them.
    fn lose_all(&mut self, mask: u64, why: &str) {
        let bit = |i: &usize| mask & !self.lost & (1 << i) != 0;
        let hit: Vec<&str> = (0..self.names.len())
            .filter(bit)
            .map(|i| slider(&self.names[i]))
            .collect();
        let all: Vec<usize> = (0..self.names.len())
            .filter(|i| hit.contains(&slider(&self.names[*i])))
            .collect();
        for i in all {
            self.lost |= 1 << i;
            self.why.entry(i).or_insert_with(|| why.to_string());
        }
    }

    /// An f64 for the node `t`, with bits that no other node has.
    fn give(&mut self, t: u32, v: f64) -> f64 {
        if let Some(b) = self.given.get(&t) {
            return f64::from_bits(*b);
        }
        if !v.is_finite() {
            self.lose(t, "a value that is not finite");
            return v;
        }
        // Not the value itself: a node can have the value of an ordinary constant here.
        let step = (v.abs() * 2f64.powi(-44)).max(1e-290);
        let mut out = v + step * (1 + t % 997) as f64;
        while self.bits.contains_key(&out.to_bits()) {
            out += step;
        }
        self.bits.insert(out.to_bits(), t);
        self.given.insert(t, out.to_bits());
        out
    }

    /// The program holds while `node > at` answers `holds`.
    fn guard(&mut self, node: u32, at: f64, holds: bool) {
        let g = Guard { node, at, holds };
        if node != 0 && at.is_finite() && !self.guards.contains(&g) {
            self.guards.push(g);
        }
    }

    fn found(&self, v: f64) -> u32 {
        self.bits.get(&v.to_bits()).copied().unwrap_or(0)
    }

    // -------------------------------------------------- after the trace --

    /// The node that gave this f64.
    pub fn node_of(&self, v: f64) -> Option<u32> {
        self.bits.get(&v.to_bits()).copied()
    }

    /// The sliders whose param some code read as a plain number, with the place.
    pub fn lost(&self) -> Vec<(String, String)> {
        let mut out: Vec<(String, String)> = Vec::new();
        for i in (0..self.names.len()).filter(|i| self.lost >> i & 1 == 1) {
            let name = slider(&self.names[i]);
            if !out.iter().any(|(n, _)| n == name) {
                out.push((name.into(), self.why.get(&i).cloned().unwrap_or_default()));
            }
        }
        out
    }

    /// Refuse the param `name`.
    pub fn refuse_param(&mut self, name: &str, why: &str) {
        if let Some(i) = self.names.iter().position(|n| n == name) {
            self.lose_all(1 << i, why);
        }
    }

    /// Refuse each param that reaches `t`.
    pub fn refuse(&mut self, t: u32, why: &str) {
        self.lose(t, why);
    }

    /// The names of the params that reach `t`.
    pub fn params_of(&self, t: u32) -> Vec<&str> {
        let mask = self.at(t).mask;
        (0..self.names.len())
            .filter(|i| mask >> i & 1 == 1)
            .map(|i| self.names[i].as_str())
            .collect()
    }

    /// The program of `outputs`: only the nodes that they and the guards read. A param that is
    /// live and reaches no output can still decide a form, so its guards are here too.
    pub fn program(&self, outputs: &[u32]) -> Program {
        let mut index: HashMap<u32, u32> = HashMap::new();
        let mut keep: Vec<u32> = Vec::new();
        let mut open: Vec<u32> = outputs.to_vec();
        let reads: u64 = outputs
            .iter()
            .map(|t| self.at(*t).mask)
            .fold(0, |a, b| a | b);
        let guards: Vec<&Guard> = self
            .guards
            .iter()
            .filter(|g| self.at(g.node).mask & reads != 0 || self.live(g.node))
            .collect();
        open.extend(guards.iter().map(|g| g.node));
        let mut seen = std::collections::HashSet::new();
        while let Some(t) = open.pop() {
            if !seen.insert(t) {
                continue;
            }
            keep.push(t);
            let n = self.at(t);
            match n.op {
                Op::Const | Op::Param => {}
                _ => {
                    open.push(n.a);
                    if n.b != 0 {
                        open.push(n.b);
                    }
                }
            }
        }
        // an operand comes before the operation
        keep.sort_unstable();
        let mut out = Program {
            params: self.names.clone(),
            ..Program::default()
        };
        let mut tables: HashMap<u32, u32> = HashMap::new();
        for t in keep {
            let n = self.at(t);
            let step = match n.op {
                Op::Const => Step {
                    op: n.op,
                    a: 0,
                    b: 0,
                    v: n.v,
                },
                Op::Param => Step {
                    op: n.op,
                    a: n.a,
                    b: 0,
                    v: 0.0,
                },
                op => {
                    let v = if matches!(op, Op::MeanStep | Op::MeanClamp) {
                        let at = *tables.entry(n.table).or_insert_with(|| {
                            out.tables.push(self.tables[n.table as usize].clone());
                            out.tables.len() as u32 - 1
                        });
                        f64::from(at)
                    } else {
                        0.0
                    };
                    let b = if n.b == 0 { 0 } else { index[&n.b] };
                    Step {
                        op,
                        a: index[&n.a],
                        b,
                        v,
                    }
                }
            };
            index.insert(t, out.steps.len() as u32);
            out.steps.push(step);
        }
        out.guards = guards
            .iter()
            .map(|g| (index[&g.node], g.at, g.holds))
            .collect();
        out.outputs = outputs.iter().map(|t| index[t]).collect();
        out
    }
}

/// One step of a [`Program`]. `a` and `b` are the indexes of earlier steps. `Const` holds
/// its value in `v`, `Param` holds the index of its param in `a`, and a mean holds the
/// index of its table in `v`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Step {
    pub op: Op,
    pub a: u32,
    pub b: u32,
    pub v: f64,
}

/// A list of numbers as functions of the params.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Program {
    pub params: Vec<String>,
    pub steps: Vec<Step>,
    pub tables: Vec<Vec<f64>>,
    /// `(step, at, holds)`: the program holds where `step > at` answers `holds`.
    pub guards: Vec<(u32, f64, bool)>,
    /// The step of each output.
    pub outputs: Vec<u32>,
}

/// Does a guard of a [`Program`] hold where its steps have the values `v`?
fn keeps(v: &[f64], (step, at, holds): &(u32, f64, bool)) -> bool {
    let x = v[*step as usize];
    !x.is_nan() && (x > *at) == *holds
}

impl Program {
    /// The outputs at `params`, in the order of [`Program::params`]. `None` where the
    /// program does not hold: a guard fails, or an output is not finite.
    pub fn eval(&self, params: &[f64]) -> Option<Vec<f64>> {
        let v = self.values(params);
        if self.guards.iter().any(|g| !keeps(&v, g)) {
            return None;
        }
        let out: Vec<f64> = self.outputs.iter().map(|s| v[*s as usize]).collect();
        out.iter().all(|x| x.is_finite()).then_some(out)
    }

    /// Does each guard hold at `params`?
    fn holding(&self, params: &[f64]) -> Vec<bool> {
        let v = self.values(params);
        self.guards.iter().map(|g| keeps(&v, g)).collect()
    }

    /// The value of each step at `params`.
    fn values(&self, params: &[f64]) -> Vec<f64> {
        let mut v: Vec<f64> = Vec::with_capacity(self.steps.len());
        for s in &self.steps {
            v.push(match s.op {
                Op::Const => s.v,
                Op::Param => params[s.a as usize],
                op => {
                    let mean = matches!(op, Op::MeanStep | Op::MeanClamp);
                    let table: &[f64] = if mean {
                        &self.tables[s.v as usize]
                    } else {
                        &[]
                    };
                    op.apply(v[s.a as usize], v[s.b as usize], table)
                }
            });
        }
        v
    }

    /// The wire form: `steps` holds `[op, value]` for a constant, `[op, index]` for a
    /// param, `[op, a, b]` for an operation and `[op, a, b, table]` for a mean.
    pub fn to_json(&self) -> Value {
        let steps: Vec<Value> = (self.steps.iter())
            .map(|s| match s.op {
                Op::Const => json!([s.op.name(), s.v]),
                Op::Param => json!([s.op.name(), s.a]),
                Op::MeanStep | Op::MeanClamp => json!([s.op.name(), s.a, s.b, s.v as u32]),
                _ => json!([s.op.name(), s.a, s.b]),
            })
            .collect();
        json!({ "params": self.params, "steps": steps, "tables": self.tables,
                "guards": self.guards, "outputs": self.outputs })
    }

    /// Read the wire form. `None` for a step that this version does not know, or that
    /// reads a step after itself.
    pub fn from_json(v: &Value) -> Option<Program> {
        let read = |v: &Value| serde_json::from_value(v.clone()).ok();
        let params: Vec<String> = read(&v["params"])?;
        let tables: Vec<Vec<f64>> = serde_json::from_value(v["tables"].clone()).ok()?;
        let mut steps = Vec::new();
        for (i, s) in v["steps"].as_array()?.iter().enumerate() {
            let op = Op::ALL.into_iter().find(|op| s[0] == op.name())?;
            let index = |k: usize, below: usize| {
                let n = s[k].as_u64()?;
                (n < below as u64).then_some(n as u32)
            };
            steps.push(match op {
                Op::Const => Step {
                    op,
                    a: 0,
                    b: 0,
                    v: s[1].as_f64()?,
                },
                Op::Param => Step {
                    op,
                    a: index(1, params.len())?,
                    b: 0,
                    v: 0.0,
                },
                Op::MeanStep | Op::MeanClamp => {
                    let table = index(3, tables.len())?;
                    Step {
                        op,
                        a: index(1, i)?,
                        b: index(2, i)?,
                        v: f64::from(table),
                    }
                }
                _ => Step {
                    op,
                    a: index(1, i)?,
                    b: index(2, i)?,
                    v: 0.0,
                },
            });
        }
        let outputs: Vec<u32> = serde_json::from_value(v["outputs"].clone()).ok()?;
        let guards: Vec<(u32, f64, bool)> = serde_json::from_value(v["guards"].clone()).ok()?;
        let all = steps.len() as u32;
        (outputs
            .iter()
            .chain(guards.iter().map(|g| &g.0))
            .all(|s| *s < all))
        .then_some(Program {
            params,
            steps,
            tables,
            guards,
            outputs,
        })
    }
}

// ------------------------------------------------- the marks of a `Num` --

/// The mark of an operation of the value layer.
pub(crate) fn mark(op: Op, a: (u32, f64), b: Option<(u32, f64)>, v: f64) -> u32 {
    with(|t| t.apply(op, a, b, 0, v)).unwrap_or(0)
}

/// Some code read a marked number as a plain one.
#[cold]
pub(crate) fn lose(t: u32, at: &std::panic::Location<'_>) {
    with(|tape| {
        if tape.live(t) {
            tape.lose(t, &at.to_string());
        }
    });
}

/// The f64 of a number for code that keeps its mark (the module text says how).
pub fn out(n: &Num) -> f64 {
    match n.mark() {
        0 => n.f(),
        t => with(|tape| {
            if tape.live(t) {
                tape.give(t, n.peek())
            } else {
                n.peek()
            }
        })
        .unwrap_or(n.peek()),
    }
}

// --------------------------------------------- the arithmetic of a lowering --

fn f64_op(op: Op, a: f64, b: Option<f64>, table: impl FnOnce() -> Vec<f64>) -> Option<f64> {
    if !active() {
        return None;
    }
    with(|t| {
        let (ta, tb) = (t.found(a), b.map_or(0, |b| t.found(b)));
        if ta == 0 && tb == 0 {
            return None;
        }
        let mean = matches!(op, Op::MeanStep | Op::MeanClamp);
        let table = if mean { table() } else { Vec::new() };
        let v = op.apply(a, b.unwrap_or(0.0), &table);
        let index = t.tables.len() as u32;
        if mean {
            t.tables.push(table);
        }
        let node = t.apply(op, (ta, a), b.map(|b| (tb, b)), index, v);
        Some(if node == 0 { v } else { t.give(node, v) })
    })
    .flatten()
}

macro_rules! lowered {
    ($($(#[$doc:meta])* $name:ident($op:ident) = |$a:ident, $b:ident| $plain:expr;)*) => {$(
        $(#[$doc])*
        pub fn $name($a: f64, $b: f64) -> f64 {
            f64_op(Op::$op, $a, Some($b), Vec::new).unwrap_or_else(|| $plain)
        }
    )*};
}

lowered! {
    /// `a + b`.
    add(Add) = |a, b| a + b;
    /// `a * b`.
    mul(Mul) = |a, b| a * b;
    /// `a / b`.
    div(Div) = |a, b| a / b;
    /// `f64::min`.
    min(Min) = |a, b| a.min(b);
    /// `f64::max`.
    max(Max) = |a, b| a.max(b);
}

/// `-a`.
pub fn neg(a: f64) -> f64 {
    f64_op(Op::Neg, a, None, Vec::new).unwrap_or(-a)
}

/// `f64::clamp`.
pub fn clamp(a: f64, lo: f64, hi: f64) -> f64 {
    if active() {
        min(max(a, lo), hi)
    } else {
        a.clamp(lo, hi)
    }
}

/// `a > at`, which decides the FORM of what the lowering writes. The program then holds
/// only where the answer is the same.
pub fn above(a: f64, at: f64) -> bool {
    if active() {
        with(|t| t.guard(t.found(a), at, a > at));
    }
    a > at
}

/// The f64 of a number for a test of `lo <= n <= hi`. The program then holds only where the
/// two answers are the same.
pub(crate) fn within(n: &Num, lo: f64, hi: f64) -> f64 {
    let v = n.peek();
    if n.mark() != 0 {
        with(|t| [lo, hi].map(|at| t.guard(n.mark(), at, v > at)));
    }
    v
}

/// The f64 of a number for a test of "is it one of `items`". Where the value is one of them,
/// the program holds only while it is one of them, to `slack`.
pub(crate) fn one_of(n: &Num, items: &[f64], slack: f64) -> f64 {
    let v = n.peek();
    if n.mark() != 0 {
        with(|t| {
            // the distance to the nearest item
            let mut least = (0, f64::INFINITY);
            for x in items {
                let d = t.apply(Op::Sub, (n.mark(), v), Some((0, *x)), 0, v - x);
                let d = (
                    t.apply(Op::Abs, (d, v - x), None, 0, (v - x).abs()),
                    (v - x).abs(),
                );
                least = match least.0 {
                    0 => d,
                    _ => {
                        let m = least.1.min(d.1);
                        (t.apply(Op::Min, least, Some(d), 0, m), m)
                    }
                };
            }
            t.guard(least.0, slack, least.1 > slack);
        });
    }
    v
}

/// The value `v` of the mark `t` rounds to `n`, and the caller reads only `n`. The program then
/// holds only where the value rounds to `n`. `false` for a value that is halfway to another one.
pub(crate) fn rounds(t: u32, v: f64, n: i64) -> bool {
    const SLACK: f64 = 1e-9;
    let (lo, hi) = (n as f64 - 0.5 + SLACK, n as f64 + 0.5 - SLACK);
    if !(v > lo && v < hi) {
        return false;
    }
    with(|tape| [(lo, true), (hi, false)].map(|(at, holds)| tape.guard(t, at, holds)));
    true
}

/// The mean of `smoothstep(lo, hi, ·)` over `table`, or of `clamp(·, lo, hi)`: `None` when
/// no tape reads `lo` or `hi`.
pub(crate) fn mean(step: bool, lo: f64, hi: f64, table: impl FnOnce() -> Vec<f64>) -> Option<f64> {
    f64_op(
        if step { Op::MeanStep } else { Op::MeanClamp },
        lo,
        Some(hi),
        table,
    )
}

/// Does a tape run?
pub fn active() -> bool {
    ACTIVE.with(Cell::get)
}

/// The node that gave this f64 to the tape that runs, or 0.
pub fn node_of(v: f64) -> u32 {
    if active() {
        with(|t| t.found(v)).unwrap_or(0)
    } else {
        0
    }
}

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
            with(|t| t.open = at);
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

/// Equal to 1e-9, relative to the larger one above 1 and absolute below it.
pub fn near(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-9 * a.abs().max(b.abs()).max(1.0)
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

#[cfg(test)]
mod tests {
    use super::*;

    fn traced<T>(params: &[f64], f: impl FnOnce(&[Num]) -> T) -> (T, Tape) {
        let p: Vec<_> = params
            .iter()
            .enumerate()
            .map(|(i, v)| (format!("p{i}"), *v))
            .collect();
        trace(&p, |n| f(&n))
    }

    #[test]
    fn a_program_follows_the_arithmetic() {
        let (x, tape) = traced(&[3.0, 0.5], |p| out(&p[0].mul(&p[1]).add(&p[0])));
        assert!((x - 4.5).abs() < 1e-9);
        let program = tape.program(&[tape.node_of(x).expect("a node")]);
        assert_eq!(program.eval(&[10.0, 0.25]), Some(vec![12.5]));
        assert_eq!(Program::from_json(&program.to_json()), Some(program));
        assert!(tape.lost().is_empty());
    }

    /// The type refuses: code that reads the f64 needs no change to be safe.
    #[test]
    fn a_plain_read_refuses_the_params_below_it() {
        let ((), tape) = traced(&[3.0, 0.5, 0.25], |p| {
            let _ = p[0].mul(&p[1]).f() > 1.0;
        });
        let lost: Vec<String> = tape.lost().into_iter().map(|l| l.0).collect();
        assert_eq!(lost, ["p0", "p1"]);
        assert!(
            tape.lost()[0].1.contains("link.rs"),
            "the reason names the line that reads"
        );
    }

    #[test]
    fn two_equal_numbers_have_two_nodes() {
        let ((a, b), tape) = traced(&[0.5, 0.5], |p| (out(&p[0]), out(&p[1])));
        assert_ne!(a.to_bits(), b.to_bits());
        assert_eq!(tape.params_of(tape.node_of(a).unwrap()), ["p0"]);
        assert_eq!(tape.params_of(tape.node_of(b).unwrap()), ["p1"]);
        assert_eq!(
            tape.node_of(0.5),
            None,
            "a number that no param reaches has no node"
        );
    }

    #[test]
    fn a_threshold_of_the_lowering_is_a_guard() {
        let (x, tape) = traced(&[0.5], |p| out(&p[0]));
        let (above, tape) = resume(tape, || above(x, 0.25));
        assert!(above);
        let program = tape.program(&[tape.node_of(x).unwrap()]);
        assert_eq!(program.eval(&[0.75]), Some(vec![0.75]));
        assert_eq!(
            program.eval(&[0.2]),
            None,
            "the other side of the threshold needs a build"
        );
    }

    #[test]
    fn a_program_with_a_step_out_of_order_does_not_read() {
        let p = json!({"params": ["p"], "steps": [["neg", 0, 0]], "tables": [], "guards": [],
                       "outputs": [0]});
        assert_eq!(Program::from_json(&p), None);
    }

    /// Each operation at some points, for the twin in `ide/shared/slider-link.mjs`.
    #[test]
    fn the_fixture_holds_the_values_of_each_operation() {
        let points = [
            [0.3, 0.7],
            [-1.25, 0.5],
            [2.75, -0.5],
            [0.0, 1.0],
            [0.99, 0.2],
            [-0.4, -3.0],
        ];
        let step = |op, a, b, v| Step { op, a, b, v };
        let mut cases = Vec::new();
        for op in Op::ALL {
            let program = Program {
                params: vec!["a".into(), "b".into()],
                steps: vec![
                    step(Op::Param, 0, 0, 0.0),
                    step(Op::Param, 1, 0, 0.0),
                    match op {
                        Op::Const => step(op, 0, 0, 0.375),
                        Op::Param => step(op, 1, 0, 0.0),
                        _ => step(op, 0, 1, 0.0),
                    },
                ],
                tables: vec![vec![0.1, 0.35, 0.6, 0.85]],
                guards: vec![(0, 2.0, false)],
                outputs: vec![2],
            };
            let values: Vec<Value> = points.iter().map(|p| json!([p, program.eval(p)])).collect();
            assert_eq!(
                Program::from_json(&program.to_json()),
                Some(program.clone())
            );
            cases.push(json!({ "program": program.to_json(), "points": values }));
        }
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../ide/test/fixtures/link-programs.json"
        );
        let now = serde_json::to_string(&cases).unwrap() + "\n";
        if std::env::var_os("REGOLD").is_some() {
            std::fs::write(path, &now).unwrap();
        }
        let have = std::fs::read_to_string(path).unwrap_or_default();
        assert!(
            have == now,
            "{path} is out of date. Run with REGOLD=1, then `npm run test:unit`."
        );
    }
}
