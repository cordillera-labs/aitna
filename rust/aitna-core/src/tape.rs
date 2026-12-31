//! The TAPE: which operations gave a number, from the params of a trace.
//!
//! It is the lower half of [`crate::link`], and that module text says how the two work together.
//! The tape knows numbers alone. So the value layer ([`crate::exactnum`]) can write on it, and
//! needs no module of the compiler for that.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;

use serde_json::{json, Value};

use crate::exactnum::{Num, NumVec};
use crate::vocab::open_index;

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
pub(crate) fn open_value(name: &str) -> Option<NumVec> {
    let k = open_index(name)?;
    with(|t| Some(NumVec::from_nums(t.open.get(k)?.to_vec()))).flatten()
}

/// Give the tape that runs the value of each open pick.
pub(crate) fn set_open(at: Vec<[Num; 3]>) {
    with(|t| t.open = at);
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
    pub(crate) fn holding(&self, params: &[f64]) -> Vec<bool> {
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

/// Equal to 1e-9, relative to the larger one above 1 and absolute below it.
pub fn near(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-9 * a.abs().max(b.abs()).max(1.0)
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
            tape.lost()[0].1.contains("tape.rs"),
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
