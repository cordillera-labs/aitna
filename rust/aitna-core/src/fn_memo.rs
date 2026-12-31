//! The memo of repeated user `fn` calls inside one evaluation environment.
//!
//! A program that models a surface as a `fn` calls it for the same point many
//! times. [`FnMemo`] keeps the result of a call and gives it to an equal call.
//! The result must be the one the call would compute, so the memo is NARROW: it
//! holds a call only when each input of that call is in the key or cannot
//! change while the entry lives.
//!
//! - **Which `fn`s.** [`facts`] reads the body. It accepts numbers, tuples,
//!   names, arithmetic, comparisons, blocks of `let`, the scalar builtins of
//!   [`PURE_BUILTINS`], and calls of other accepted `fn`s. Such a body has no
//!   side effect, and it evaluates each of its subexpressions exactly once.
//! - **The arguments** are numbers or tuples of numbers, compared by exact form
//!   AND f64 bits ([`Num::same_repr`]). `1/10` and the INEXACT `0.1` are two keys,
//!   and so are `0.0` and `-0.0`.
//! - **A free name** resolves through the CALLER's local frames first, because
//!   [`crate::eval::Env::lookup`] walks them. The key holds the local value of
//!   each free name, or the fact that no frame binds it ([`Slot::Unbound`]).
//! - **A free name that no frame binds** reads the memo tables of the shape. The
//!   environment calls [`FnMemo::forget_scoped`] when it replaces or removes an
//!   entry of those tables. A `fn` with no free name ([`FnFacts::closed`]) does
//!   not read them and keeps its entries.
//! - **The callee of each inner call** is fixed for the environment, except
//!   where a block declares its own `fn`. The environment does not use the memo
//!   while such a declaration is in scope.
//! - **An error** is not kept.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::hash::{BuildHasherDefault, Hash, Hasher};
use std::rc::Rc;

use crate::ast::{Expr, ExprKind, StmtKind};
use crate::eval::{FnDecl, Val};
use crate::exactnum::{Num, NumVec};
use crate::signatures::signature_error;

/// What the memo does. [`set_mode`] selects the mode of each environment that
/// the thread builds after it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Mode {
    /// Give the kept result.
    #[default]
    On,
    /// Evaluate each call.
    Off,
    /// Evaluate each call that has a kept result, and panic when the result or
    /// a recorded dependency differs. It also holds the calls that are too small
    /// for `On`. A debug mode; it is slower than `Off`.
    Verify,
    /// A memo keyed on the name and the argument VALUES alone, for the whole
    /// thread. It is WRONG: each test of this module shows a program where it is.
    #[cfg(test)]
    Naive,
}

thread_local! {
    static MODE: Cell<Mode> = const { Cell::new(Mode::On) };
    static VERIFIED: Cell<u64> = const { Cell::new(0) };
}

/// How many kept results [`Mode::Verify`] compared on this thread.
pub fn verified_calls() -> u64 {
    VERIFIED.with(Cell::get)
}

pub(crate) fn note_verified() {
    VERIFIED.with(|v| v.set(v.get() + 1));
}

/// Set the mode of the environments this thread builds from now on.
pub fn set_mode(mode: Mode) {
    MODE.with(|m| m.set(mode));
}

pub(crate) fn mode() -> Mode {
    MODE.with(Cell::get)
}

/// A hasher for the short keys of the evaluator (names and f64 bits). The keys
/// come from one program and the tables live for one compile, so the table needs
/// speed and not a defence against chosen keys.
#[derive(Default, Clone, Copy)]
pub(crate) struct QuickHasher(u64);

impl Hasher for QuickHasher {
    fn finish(&self) -> u64 {
        self.0 ^ (self.0 >> 29)
    }
    fn write(&mut self, bytes: &[u8]) {
        for chunk in bytes.chunks(8) {
            let mut w = [0u8; 8];
            w[..chunk.len()].copy_from_slice(chunk);
            self.write_u64(u64::from_le_bytes(w));
        }
    }
    fn write_u8(&mut self, v: u8) {
        self.write_u64(v.into());
    }
    fn write_usize(&mut self, v: usize) {
        self.write_u64(v as u64);
    }
    fn write_u64(&mut self, v: u64) {
        let h = (self.0 ^ v).wrapping_mul(0x9e37_79b9_7f4a_7c15);
        self.0 = h ^ (h >> 32);
    }
}

pub(crate) type Quick = BuildHasherDefault<QuickHasher>;

/// One local scope: a call frame, a block, or a closure binding.
pub(crate) type Frame = HashMap<String, Val, Quick>;

/// One frame, and the expression of each `let` in it that a site can need the
/// SYNTAX of ([`Locals::bind_let`]).
#[derive(Default)]
pub(crate) struct Level {
    vals: Frame,
    lets: Vec<(String, Rc<Expr>)>,
}

/// The stack of local scopes, and each name that any scope ever bound.
#[derive(Default)]
pub(crate) struct Locals {
    frames: Vec<Level>,
    /// Grows only. A name outside it is in no frame, so the key of a call needs
    /// a search only for the free names inside it.
    ever: HashSet<String, Quick>,
}

impl Locals {
    pub(crate) fn push(&mut self, frame: Frame) {
        for name in frame.keys() {
            self.note(name);
        }
        self.frames.push(Level { vals: frame, lets: Vec::new() });
    }
    pub(crate) fn len(&self) -> usize {
        self.frames.len()
    }
    pub(crate) fn pop(&mut self) {
        self.frames.pop();
    }
    /// Bind `name` in the innermost scope.
    pub(crate) fn bind(&mut self, name: &str, v: Val) {
        self.note(name);
        self.frames.last_mut().expect("an open scope").vals.insert(name.to_string(), v);
    }
    /// Give `name` another value in the frame `at`, and return the old one.
    pub(crate) fn rebind(&mut self, at: usize, name: &str, v: Val) -> Option<Val> {
        self.frames.get_mut(at)?.vals.insert(name.to_string(), v)
    }
    /// [`Locals::bind`] for a `let`. It keeps the expression of a call, a name or a
    /// list alone: no site reads the syntax of arithmetic, and a block runs for each
    /// copy, so a kept expression costs a clone.
    pub(crate) fn bind_let(&mut self, name: &str, v: Val, e: &Expr) {
        self.bind(name, v);
        let kept = match &e.kind {
            ExprKind::Name(_) | ExprKind::Clause { .. } | ExprKind::At(..) | ExprKind::List(_) => true,
            ExprKind::Call { head, .. } => !matches!(&head.kind,
                ExprKind::Name(h) if PURE_BUILTINS.contains(&h.as_str())),
            _ => false,
        };
        if kept {
            let level = self.frames.last_mut().expect("an open scope");
            level.lets.push((name.to_string(), Rc::new(e.clone())));
        }
    }
    /// The first `depth` frames, searched from the innermost: the depth that the
    /// definition of `name` sees, and the expression of its `let`. `None` when no
    /// frame binds the name.
    pub(crate) fn definition(&self, name: &str, depth: usize) -> Option<(usize, Option<Rc<Expr>>)> {
        let i = self.frames[..depth].iter().rposition(|l| l.vals.contains_key(name))?;
        let e = self.frames[i].lets.iter().rev().find(|(n, _)| n == name);
        Some((i + 1, e.map(|(_, e)| Rc::clone(e))))
    }
    fn note(&mut self, name: &str) {
        if !self.ever.contains(name) {
            self.ever.insert(name.to_string());
        }
    }
    pub(crate) fn get(&self, name: &str) -> Option<&Val> {
        self.frames.iter().rev().find_map(|f| f.vals.get(name))
    }
    /// Take the frames away for the body of a file-level `fn`, which sees none
    /// of them; [`Locals::restore`] puts them back.
    pub(crate) fn take(&mut self) -> Vec<Level> {
        std::mem::take(&mut self.frames)
    }
    pub(crate) fn restore(&mut self, frames: Vec<Level>) {
        self.frames = frames;
    }
    /// Take away each frame above the first `depth`; [`Locals::extend`] puts them
    /// back.
    pub(crate) fn split_off(&mut self, depth: usize) -> Vec<Level> {
        self.frames.split_off(depth)
    }
    pub(crate) fn extend(&mut self, frames: Vec<Level>) {
        self.frames.extend(frames);
    }
}

/// The scalar builtins a kept body may call. Each reads its positional arguments
/// and nothing else, and its signature gives their number. No entry is an operator
/// head, so `refuse_callable_shadow` has nothing to test.
pub(crate) const PURE_BUILTINS: &[&str] = &[
    "abs", "acos", "asin", "atan", "atan2", "ceil", "cos", "deg", "floor", "hash", "max", "min",
    "mod", "rand", "sin", "sqrt", "tan", "turns",
];

/// A call of one of [`PURE_BUILTINS`] that its signature allows.
pub(crate) fn is_pure_call(h: &str, npos: usize, named: &[(String, Expr)]) -> bool {
    PURE_BUILTINS.contains(&h) && signature_error(h, npos, named, &[]).is_none()
}

/// What the memo knows of one accepted `fn`, from its body alone.
pub(crate) struct FnFacts {
    /// The names the body, or a `fn` it calls, reads outside its own frames, in
    /// first-read order. EMPTY for a file-level `fn`: its caller's frames are not
    /// visible to it.
    pub(crate) free: Vec<String>,
    /// The body and the `fn`s it calls read no name outside their own frames.
    pub(crate) closed: bool,
    /// Expression nodes one call evaluates, inner calls included.
    pub(crate) cost: usize,
    /// The part of `free` that is in [`Locals::ever`], and the size of that set
    /// when the part was computed.
    in_locals: RefCell<(usize, Rc<[String]>)>,
}

/// A call below this many nodes costs about as much as its key. From a sweep on
/// a program with 474,000 calls: 1 to 20 give the same speed within the noise (12
/// executes 1.4 % fewer instructions than 20), 40 and 80 are slower, and 20 holds
/// the fewest bytes of the fast values.
const MIN_COST: usize = 20;

/// The facts of the declarations of one environment, by [`FnDecl::id`].
#[derive(Default)]
pub(crate) struct FactTable(Vec<Fact>);

#[derive(Default, Clone)]
enum Fact {
    #[default]
    Unknown,
    /// Also the state while the body is read, so a recursive `fn` is refused.
    Refused,
    Known(Rc<FnFacts>),
}

impl FactTable {
    /// The facts of `decl`, `None` when the memo does not accept it. `resolve`
    /// gives the declaration a call of a name reaches from a file-level (`true`)
    /// or a shape-level (`false`) body.
    pub(crate) fn get(
        &mut self,
        decl: &FnDecl,
        resolve: &dyn Fn(&str, bool) -> Option<Rc<FnDecl>>,
    ) -> Option<Rc<FnFacts>> {
        let id = decl.id?;
        if self.0.len() <= id {
            self.0.resize(id + 1, Fact::Unknown);
        }
        match &self.0[id] {
            Fact::Known(f) => return Some(f.clone()),
            Fact::Refused => return None,
            Fact::Unknown => self.0[id] = Fact::Refused,
        }
        if decl.has_head_param() {
            return None;
        }
        let mut w = Walk { table: self, resolve, file: decl.file, bound: Vec::new(), free: Vec::new(), closed: true, cost: 0 };
        w.bound.extend(decl.params.iter().map(|(p, _)| p.clone()));
        w.expr(&decl.body)?;
        let (mut free, closed, cost) = (w.free, w.closed, w.cost);
        if decl.file {
            free.clear();
        }
        let f = Rc::new(FnFacts { free, closed, cost, in_locals: RefCell::new((0, Rc::from([]))) });
        self.0[id] = Fact::Known(f.clone());
        Some(f)
    }
}

/// One pass over a body. Each method gives `None` to refuse the `fn`.
struct Walk<'t> {
    table: &'t mut FactTable,
    resolve: &'t dyn Fn(&str, bool) -> Option<Rc<FnDecl>>,
    file: bool,
    bound: Vec<String>,
    free: Vec<String>,
    closed: bool,
    cost: usize,
}

impl Walk<'_> {
    fn read(&mut self, name: &str) {
        if !self.bound.iter().any(|b| b == name) {
            self.closed = false;
            if !self.free.iter().any(|f| f == name) {
                self.free.push(name.to_string());
            }
        }
    }

    fn expr(&mut self, e: &Expr) -> Option<()> {
        // A long chain of `fn`s: without the memo the value is the same.
        let _in = crate::eval::stack_level().ok()?;
        self.cost = self.cost.saturating_add(1);
        match &e.kind {
            ExprKind::Num(_) => Some(()),
            ExprKind::Name(n) => {
                self.read(n);
                Some(())
            }
            ExprKind::Vec(items) => items.iter().try_for_each(|x| self.expr(x)),
            ExprKind::Unary(op, x) if matches!(op.as_str(), "-" | "neg" | "√" | "°" | "◌") => self.expr(x),
            ExprKind::Bin(op, l, r)
                if matches!(op.as_str(), "+" | "-" | "*" | "/" | "<" | ">" | "<=" | ">=" | "==" | "!=") =>
            {
                self.expr(l)?;
                self.expr(r)
            }
            ExprKind::Call { head, pos, named } => {
                let ExprKind::Name(h) = &head.kind else { return None };
                self.call(h, pos, named)
            }
            ExprKind::Closure { params, body } if params.is_empty() => {
                let depth = self.bound.len();
                for st in &body.locals {
                    let StmtKind::Let { name, value, .. } = &st.kind else { return None };
                    if is_head(name) {
                        return None;
                    }
                    self.expr(value)?;
                    self.bound.push(name.clone());
                }
                self.expr(&body.result)?;
                self.bound.truncate(depth);
                Some(())
            }
            _ => None,
        }
    }

    /// A call whose arguments all evaluate, each one time: a call that its
    /// signature refuses is not accepted here.
    fn call(&mut self, h: &str, pos: &[Expr], named: &[(String, Expr)]) -> Option<()> {
        if is_head(h) {
            return None;
        }
        pos.iter().chain(named.iter().map(|(_, e)| e)).try_for_each(|x| self.expr(x))?;
        let Some(decl) = (self.resolve)(h, self.file) else {
            return is_pure_call(h, pos.len(), named).then_some(());
        };
        let rest = decl.params.get(pos.len()..)?;
        if named.len() != rest.len() || !rest.iter().all(|(p, _)| named.iter().any(|(k, _)| k == p)) {
            return None;
        }
        let f = self.table.get(&decl, self.resolve)?;
        self.cost = self.cost.saturating_add(f.cost);
        self.closed &= f.closed;
        for n in &f.free {
            self.read(n);
        }
        Some(())
    }
}

/// Is `name` a built-in head that a callable binding may not take
/// (E-SHADOW-HEAD)? The evaluator then reads more than the value of the name.
pub(crate) fn is_head(name: &str) -> bool {
    crate::vocab::OPERATOR_HEADS.binary_search(&name).is_ok()
}

/// One value of a key, or a kept result.
#[derive(Clone, Debug)]
pub(crate) enum Slot {
    Num(Num),
    Vec(Box<NumVec>),
    /// No local frame binds this free name.
    Unbound,
}

impl Slot {
    /// `None` for a value that is not a number or a tuple: it has no cheap key
    /// with an exact equality.
    fn of(v: &Val) -> Option<Slot> {
        match v {
            Val::Num(n) => Some(Slot::Num(n.clone())),
            Val::Vec(t) => Some(Slot::Vec(Box::new(t.clone()))),
            _ => None,
        }
    }
    fn val(&self) -> Val {
        match self {
            Slot::Num(n) => Val::Num(n.clone()),
            Slot::Vec(t) => Val::Vec((**t).clone()),
            Slot::Unbound => unreachable!("a result is a value"),
        }
    }
    fn weight(&self) -> usize {
        std::mem::size_of::<Slot>()
            + match self {
                Slot::Num(n) => n.heap_bytes(),
                Slot::Vec(t) => std::mem::size_of::<NumVec>() + t.heap_bytes(),
                Slot::Unbound => 0,
            }
    }
}

impl PartialEq for Slot {
    fn eq(&self, o: &Slot) -> bool {
        match (self, o) {
            (Slot::Num(a), Slot::Num(b)) => a.same_repr(b),
            (Slot::Vec(a), Slot::Vec(b)) => a.same_repr(b),
            (Slot::Unbound, Slot::Unbound) => true,
            _ => false,
        }
    }
}

/// One call: the declaration, its arguments in parameter order, then the local
/// value of each free name of [`FnFacts::in_locals`]. That list only grows, so two
/// keys of one declaration with equal lengths name the same slots.
#[derive(PartialEq)]
pub(crate) struct Key {
    id: usize,
    slots: Box<[Slot]>,
}

impl Eq for Key {}

impl Hash for Key {
    fn hash<H: Hasher>(&self, h: &mut H) {
        h.write_usize(self.id);
        for s in &self.slots {
            match s {
                Slot::Num(n) => h.write_u64(n.peek().to_bits()),
                Slot::Vec(t) => t.peek().iter().for_each(|f| h.write_u64(f.to_bits())),
                Slot::Unbound => h.write_u8(1),
            }
        }
    }
}

/// The most bytes the kept entries of ALL environments of a thread may hold, by
/// [`Slot::weight`]. A compile has one live environment for each sub-shape that is
/// open, so the bound is not per environment.
const LIMIT: usize = 24 << 20;

thread_local! {
    /// The weight of the entries this thread keeps now.
    static HELD: Cell<usize> = const { Cell::new(0) };
}

/// The bytes that the kept entries of this thread hold now, by estimate.
pub fn held_bytes() -> usize {
    HELD.with(Cell::get)
}

#[derive(Default)]
struct Table {
    map: HashMap<Key, Slot, Quick>,
    weight: usize,
}

impl Table {
    fn insert(&mut self, key: Key, slot: Slot, weight: usize) {
        self.map.insert(key, slot);
        self.weight += weight;
        HELD.with(|h| h.set(h.get() + weight));
    }
    fn clear(&mut self) {
        // the buckets too: they are part of the bound
        self.map = HashMap::default();
        HELD.with(|h| h.set(h.get() - self.weight));
        self.weight = 0;
    }
}

impl Drop for Table {
    fn drop(&mut self) {
        self.clear();
    }
}

pub(crate) struct FnMemo {
    pub(crate) mode: Mode,
    pub(crate) facts: FactTable,
    /// Entries of the [`FnFacts::closed`] declarations, and of the others.
    closed: Table,
    scoped: Table,
    limit: usize,
    /// [`MIN_COST`], and 0 in `Verify`: a corpus of small `fn`s then still
    /// exercises the memo.
    min_cost: usize,
    /// How many calls took a kept result.
    #[cfg(test)]
    pub(crate) hits: usize,
}

impl Default for FnMemo {
    fn default() -> FnMemo {
        FnMemo {
            mode: mode(),
            facts: FactTable::default(),
            closed: Table::default(),
            scoped: Table::default(),
            limit: LIMIT,
            min_cost: if mode() == Mode::Verify { 0 } else { MIN_COST },
            #[cfg(test)]
            hits: 0,
        }
    }
}

impl FnMemo {
    /// The key of a call, `None` when the memo does not hold it.
    pub(crate) fn key(&self, decl: &FnDecl, facts: &FnFacts, args: &[Val], locals: &Locals) -> Option<Key> {
        if facts.cost < self.min_cost {
            return None;
        }
        let names = {
            let mut c = facts.in_locals.borrow_mut();
            if c.0 != locals.ever.len() {
                *c = (locals.ever.len(), facts.free.iter().filter(|n| locals.ever.contains(*n)).cloned().collect());
            }
            c.1.clone()
        };
        let mut slots = Vec::with_capacity(args.len() + names.len());
        for a in args {
            slots.push(Slot::of(a)?);
        }
        for n in names.iter() {
            slots.push(match locals.get(n) {
                Some(v) => Slot::of(v)?,
                None => Slot::Unbound,
            });
        }
        Some(Key { id: decl.id?, slots: slots.into() })
    }

    fn table(&mut self, facts: &FnFacts) -> &mut Table {
        if facts.closed { &mut self.closed } else { &mut self.scoped }
    }

    pub(crate) fn get(&mut self, facts: &FnFacts, key: &Key) -> Option<Val> {
        let v = self.table(facts).map.get(key).map(Slot::val);
        #[cfg(test)]
        {
            self.hits += usize::from(v.is_some());
        }
        v
    }

    pub(crate) fn put(&mut self, facts: &FnFacts, key: Key, v: &Val) {
        let Some(slot) = Slot::of(v) else { return };
        let w = std::mem::size_of::<(Key, Slot)>() + slot.weight() + key.slots.iter().map(Slot::weight).sum::<usize>();
        if held_bytes() + w > self.limit {
            // A full memo starts again. The entries of the OTHER environments
            // stay, so this environment can find no room and keep nothing.
            self.closed.clear();
            self.scoped.clear();
            if held_bytes() + w > self.limit {
                return;
            }
        }
        self.table(facts).insert(key, slot, w);
    }

    /// Drop each entry whose value can depend on a memo table of the shape or of
    /// its file. The environment calls this when it replaces or removes an entry
    /// of such a table. A table that only GAINS the first value of a name needs no
    /// call: a kept result read that name already, or does not read it.
    pub(crate) fn forget_scoped(&mut self) {
        self.scoped.clear();
    }

    #[cfg(test)]
    pub(crate) fn set_limits(&mut self, bytes: usize, min_cost: usize) {
        self.limit = bytes;
        self.min_cost = min_cost;
    }

    /// Two results are the same value in the same form.
    pub(crate) fn same(a: &Val, b: &Val) -> bool {
        matches!((Slot::of(a), Slot::of(b)), (Some(a), Some(b)) if a == b)
    }
}

/// The table of [`Mode::Naive`].
#[cfg(test)]
pub(crate) mod naive {
    use super::*;

    thread_local! {
        static KEPT: RefCell<Vec<(String, Vec<Val>, Val)>> = const { RefCell::new(Vec::new()) };
    }
    pub(crate) fn reset() {
        KEPT.with(|k| k.borrow_mut().clear());
    }
    pub(crate) fn get(name: &str, args: &[Val]) -> Option<Val> {
        let same = |a: &Val, b: &Val| match (a, b) {
            (Val::Num(a), Val::Num(b)) => a == b,
            (Val::Vec(a), Val::Vec(b)) => a[..] == b[..],
            _ => false,
        };
        KEPT.with(|k| {
            k.borrow()
                .iter()
                .find(|(n, xs, _)| n == name && xs.len() == args.len() && xs.iter().zip(args).all(|(a, b)| same(a, b)))
                .map(|(_, _, v)| v.clone())
        })
    }
    pub(crate) fn put(name: &str, args: &[Val], v: &Val) {
        KEPT.with(|k| k.borrow_mut().push((name.into(), args.to_vec(), v.clone())));
    }
}

#[cfg(test)]
mod tests {
    //! One program for each condition of the module docs. [`each_mode`] runs it
    //! without a memo, with the memo, with the memo in `Verify`, and with the
    //! NAIVE memo. The first three must agree and the last must not, so a test
    //! that stops covering its condition fails.
    use super::*;
    use crate::ast::Stmt;
    use crate::eval::Env;

    /// The body of the shape `s` of a program, and the program.
    fn program(src: &str) -> &'static [Stmt] {
        Box::leak(crate::parse(src).expect("parse").into_boxed_slice())
    }
    fn body(prog: &'static [Stmt], shape: &str) -> &'static [Stmt] {
        prog.iter()
            .find_map(|s| match &s.kind {
                StmtKind::Shape { name, body } if name == shape => Some(&body[..]),
                _ => None,
            })
            .expect("the shape")
    }
    fn env(src: &str) -> Env<'static> {
        let prog = program(src);
        let mut env = Env::from_body(body(prog, "s"));
        env.add_file_lets(prog);
        env
    }
    /// A value with its exact form and its bits, or the error.
    fn show(v: Result<Val, String>) -> String {
        match v {
            Ok(Val::Num(n)) => format!("{} {:016x}", n.wire(), n.f().to_bits()),
            Ok(Val::Vec(t)) => t.nums().iter().map(|n| show(Ok(Val::Num(n.clone()))) + ";").collect(),
            other => format!("{other:?}"),
        }
    }
    fn eval(env: &mut Env, e: &str) -> String {
        // a block parses as an expression only inside a program
        let prog = program(&format!("s = shape {{\n let q = {e}\n}}"));
        let StmtKind::Let { value, .. } = &body(prog, "s")[0].kind else { unreachable!() };
        show(env.eval(value))
    }

    /// Run `script` in each mode; it gives its observations and the hits.
    fn each_mode(script: impl Fn() -> (Vec<String>, usize)) -> Vec<String> {
        let run = |m| {
            naive::reset();
            crate::eval::reset_material_ids();
            set_mode(m);
            let out = script();
            set_mode(Mode::On);
            out
        };
        let (off, none) = run(Mode::Off);
        assert_eq!(none, 0);
        let (on, hits) = run(Mode::On);
        assert_eq!(on, off, "the memo changes a result");
        assert!(hits > 0, "the program does not use the memo");
        assert_eq!(run(Mode::Verify).0, off);
        assert_ne!(run(Mode::Naive).0, off, "a key of arguments alone passes this program");
        off
    }

    /// Evaluate `calls` in one environment of `src`, each twice in a row.
    fn calls(src: &str, calls: &[&str]) -> Vec<String> {
        each_mode(|| {
            let mut e = env(src);
            let out = calls.iter().flat_map(|c| [eval(&mut e, c), eval(&mut e, c)]).collect();
            (out, e.memo_hits())
        })
    }

    /// Nodes that lift a body above [`MIN_COST`] and add an exact zero.
    const PAD: &str = "(0 * (1 + 2 + 3 + 4 + 5 + 6 + 7 + 8 + 9 + 10 + 11 + 12))";

    // ---- 1. the arguments: exact form and f64 bits
    #[test]
    fn exact_and_inexact_arguments_are_two_keys() {
        // `sqrt(0.01 * 1)` is exact; `atan2` always gives an f64
        let src = format!("s = shape {{\n fn f(x) = x * 3 + {PAD}\n let i = atan2(1, 1) / atan2(1, 1)\n}}");
        let out = calls(&src, &["f(1)", "f(i)", "f(1)", "f((1, 2, 3))", "f((i, 2, 3))"]);
        assert!(out[0].starts_with("[\"rat\",\"3\"]"), "{out:?}");
        assert!(out[2].starts_with("3.0 "), "{out:?}");
    }

    #[test]
    fn a_negative_zero_is_its_own_key() {
        let src = format!("s = shape {{\n fn f(x) = atan2(x, -1) + {PAD}\n let z = atan2(0, 1)\n}}");
        let out = calls(&src, &["f(z)", "f(-z)"]);
        assert_ne!(out[0], out[2]);
    }

    #[test]
    fn a_vector_that_mixes_exact_and_inexact_parts_keeps_each_form() {
        let mut nums = vec![Num::int(1), Num::from(2.0)];
        let a = NumVec::from_nums(nums.clone());
        nums[1] = Num::int(2);
        let b = NumVec::from_nums(nums);
        assert_eq!(&a[..], &b[..]);
        assert!(a.same_repr(&a.clone()) && !a.same_repr(&b) && !b.same_repr(&NumVec::from(vec![1.0, 2.0])));
    }

    // ---- 2. every name the body reads outside its own frame
    #[test]
    fn a_callers_local_is_part_of_the_key() {
        // `k` is unbound at the shape in one program and a shape `let` in the other
        for top in ["", " let k = 100\n"] {
            let src = format!("s = shape {{\n{top} fn g(x) = x * k + {PAD}\n fn via(x) = g(x) + {PAD}\n}}");
            for f in ["g", "via"] {
                let out = calls(
                    &src,
                    &[
                        &format!("{{ let k = 2\n result {f}(1) }}"),
                        &format!("{{ let k = 3\n result {f}(1) }}"),
                        &format!("{f}(1)"),
                        &format!("{{ let k = 2\n result {f}(1) }}"),
                    ],
                );
                assert_eq!(out[0], out[6]);
                assert_eq!(top.is_empty(), out[4].contains("unbound name 'k'"), "{out:?}");
            }
        }
    }

    #[test]
    fn a_name_that_becomes_a_local_later_joins_the_key() {
        // the first two calls run before any frame ever bound `k`
        let src = format!("s = shape {{\n let k = 100\n fn g(x) = x * k + {PAD}\n fn h(k) = g(1) + {PAD}\n}}");
        let out = calls(&src, &["g(1)", "h(7)", "h(8)", "g(1)"]);
        assert_eq!(out[0], out[6]);
        assert_ne!(out[2], out[4]);
    }

    #[test]
    fn a_result_that_is_not_a_number_is_not_kept() {
        // a bare name is accepted, and here it names a part
        let mut e = env(&format!("s = shape {{\n part p = cube(1)\n fn f(x) = {{ let y = x + {PAD}\n result p }}\n}}"));
        assert!(e.memo_accepts("f"));
        assert_eq!(eval(&mut e, "f(1)"), eval(&mut e, "f(1)"));
        assert_eq!(e.memo_hits(), 0);
    }

    #[test]
    fn a_free_name_with_a_value_that_has_no_key_is_not_kept() {
        let src = format!("s = shape {{\n fn g(x) = (k + (1, 1, 1)) * x + {PAD} * (1, 1, 1)\n}}");
        let mut e = env(&src);
        let c = "{ let k = cube(1)\n result g(1) }";
        let first = eval(&mut e, c);
        assert_eq!(first, eval(&mut e, c));
        assert_eq!(e.memo_hits(), 0);
    }

    // ---- 3. the declaration each inner call reaches
    #[test]
    fn a_block_local_fn_shadows_the_callee() {
        let src = format!("s = shape {{\n fn g(x) = x + {PAD}\n fn f(x) = g(x) * 10 + {PAD}\n}}");
        let out = calls(&src, &["f(1)", "{ fn g(x) = x + 5\n result f(1) }", "f(1)", "{ fn g(x) = x + 6\n result f(1) }"]);
        assert_eq!(out[0], out[4]);
        assert!(out[0] != out[2] && out[2] != out[6], "{out:?}");
    }

    #[test]
    fn two_block_local_fns_of_one_name_do_not_share() {
        let src = format!("s = shape {{\n fn t(x) = x + {PAD}\n}}");
        let a = format!("{{ fn g(x) = x + 1 + {PAD}\n result g(1) + g(1) }}");
        let b = format!("{{ fn g(x) = x + 2 + {PAD}\n result g(1) + g(1) }}");
        let out = calls(&src, &["t(1)", &a, &b]);
        assert_ne!(out[2], out[4]);
    }

    #[test]
    fn one_name_in_the_shape_the_file_and_two_modules() {
        let lib = |k: u32| format!("let k = {k}\nfn g(x) = x * k + {PAD}\n");
        each_mode(|| {
            let src = format!("fn g(x) = x * 7 + {PAD}\nfn over(x) = g(x) + {PAD}\ns = shape {{\n fn g(x) = x * 11 + {PAD}\n}}");
            let mut e = env(&src);
            e.add_module("a", program(&lib(2)));
            e.add_module("b", program(&lib(3)));
            let calls = ["g(1)", "over(1)", "a.g(1)", "b.g(1)"];
            let out: Vec<String> = calls.iter().flat_map(|c| [eval(&mut e, c), eval(&mut e, c)]).collect();
            (out, e.memo_hits())
        });
    }

    // ---- 4. a part that moves, and each other change of a memo table
    /// `c` measures the part `p`; `f` reads it.
    fn measured() -> String {
        format!("s = shape {{\n part p = cube(1) |> move((1, 2, 3))\n let c = (p @ center).origin\n fn f(x) = c * x + {PAD} * (1, 1, 1)\n let v = f(1)\n}}")
    }
    fn moved(e: &mut Env) -> Val {
        let prog = program("s = shape {\n part p = cube(1) |> move((9, 9, 9))\n}");
        let StmtKind::Named { value, .. } = &body(prog, "s")[0].kind else { unreachable!() };
        e.eval(value).unwrap()
    }

    #[test]
    fn a_seated_part_invalidates_what_measured_it() {
        let out = each_mode(|| {
            let mut e = env(&measured());
            let mut out = vec![eval(&mut e, "f(1)"), eval(&mut e, "f(1)")];
            let p = moved(&mut e);
            e.seat("p", p);
            e.invalidate_moved_memos(&std::collections::HashSet::from(["p".to_string()]));
            out.extend([eval(&mut e, "f(1)"), eval(&mut e, "f(1)")]);
            // `unseat` gives the declaration back
            e.unseat("p");
            e.unseat("c");
            out.push(eval(&mut e, "f(1)"));
            (out, e.memo_hits())
        });
        assert_ne!(out[1], out[2]);
        assert_eq!(out[0], out[4]);
    }

    #[test]
    fn a_seated_value_is_read_at_once() {
        let out = each_mode(|| {
            let mut e = env(&measured());
            let mut out = vec![eval(&mut e, "f(1)"), eval(&mut e, "f(1)")];
            e.seat("c", Val::Vec(NumVec::from(vec![5.0, 6.0, 7.0])));
            out.push(eval(&mut e, "f(1)"));
            (out, e.memo_hits())
        });
        assert_ne!(out[1], out[2]);
    }

    #[test]
    fn a_restored_snapshot_drops_what_the_probe_kept() {
        let out = each_mode(|| {
            let mut e = env(&measured());
            let snap = e.memo_snapshot();
            // the probe measures a part that the restore then forgets
            let p = moved(&mut e);
            e.seat("p", p);
            let mut out = vec![eval(&mut e, "f(1)"), eval(&mut e, "f(1)")];
            e.memo_restore(snap);
            out.push(eval(&mut e, "f(1)"));
            (out, e.memo_hits())
        });
        assert_ne!(out[1], out[2]);
    }

    #[test]
    fn a_param_binding_belongs_to_one_environment() {
        let src = format!("s = shape {{\n param w = 1\n fn f(x) = x * w + {PAD}\n}}");
        let out = each_mode(|| {
            let mut out = Vec::new();
            let mut hits = 0;
            for w in [1, 2, 3] {
                let bind = HashMap::from([("w".to_string(), Num::int(w))]);
                let mut e = Env::from_body_with_params(body(program(&src), "s"), bind);
                out.extend([eval(&mut e, "f(1)"), eval(&mut e, "f(1)")]);
                hits += e.memo_hits();
            }
            (out, hits)
        });
        assert!(out[0] != out[2] && out[2] != out[4]);
    }

    // ---- 5. effects
    #[test]
    fn a_kept_call_still_notes_what_it_reads() {
        // `v` takes the kept result of `f(1)`. `v` must still depend on `p`, or it
        // stays at the old place after the move.
        let out = each_mode(|| {
            let mut e = env(&measured());
            let mut out = vec![eval(&mut e, "f(1)"), eval(&mut e, "v")];
            let p = moved(&mut e);
            e.seat("p", p);
            e.invalidate_moved_memos(&std::collections::HashSet::from(["p".to_string()]));
            out.push(eval(&mut e, "v"));
            (out, e.memo_hits())
        });
        assert_eq!(out[0], out[1]);
        assert_ne!(out[1], out[2]);
    }

    #[test]
    fn each_call_mints_its_own_material() {
        let src = format!("s = shape {{\n fn m(x) = material(roughness: x)\n fn t(x) = x + {PAD}\n}}");
        let out = calls(&src, &["m(1)", "t(1)", "m(1)"]);
        assert!(out[0] != out[1] && out[0] != out[4]);
    }

    #[test]
    fn a_note_of_a_layout_repeats() {
        // five studs with a pitch of 1 on a face of width 1: a W-LAYOUT note
        let src = format!(
            "s = shape {{\n let top = planar(normal: (0, 0, 1)) on cube(1)\n fn row(x) = linear(count: 5, offset: x) on top of {{ cube(0.1) }}\n fn t(x) = x + {PAD}\n}}"
        );
        let run = |m| {
            naive::reset();
            set_mode(m);
            let mut e = env(&src);
            let shown = [eval(&mut e, "row(1)"), eval(&mut e, "row(1)")];
            let notes = e.take_skips();
            set_mode(Mode::On);
            (shown, notes)
        };
        let (shown, notes) = run(Mode::Off);
        assert_eq!(notes.len(), 2, "{shown:?}");
        assert_eq!(run(Mode::On), (shown.clone(), notes.clone()));
        assert_eq!(run(Mode::Naive).1.len(), 1);
    }

    #[test]
    fn an_error_is_not_kept() {
        let src = format!("s = shape {{\n fn f(x) = 1 / x + sqrt(x) + {PAD}\n}}");
        let mut e = env(&src);
        for _ in 0..2 {
            assert!(eval(&mut e, "f(0)").contains("ZeroDivisionError"));
            assert!(eval(&mut e, "f(-1)").contains("math domain error"));
            assert!(eval(&mut e, "f()").contains("needs `x`"));
        }
        assert_eq!(e.memo_hits(), 0);
    }

    #[test]
    fn only_a_pure_scalar_body_is_accepted() {
        let accepted = |decls: &str| {
            let mut e = env(&format!("fn top(x) = x + tau\ns = shape {{\n part p = cube(1)\n let k = 2\n{decls}\n}}"));
            e.memo_accepts("f")
        };
        for ok in [
            "fn f(x) = x * 45° + (1/7)◌ - √x",
            "fn f(x) = { let a = x + k\n result (a, min(a, 1), max(a, 1, k), hash(a, 2)) }",
            "fn g(a, b) = a - b\nfn f(x) = g(b: x, a: 1) + g(x, b: 2) + top(x)",
        ] {
            assert!(accepted(ok), "{ok}");
        }
        for no in [
            "fn f(x) = cube(x)",
            "fn f(x) = (p @ center).origin",
            "fn f(x) = x |> move((1, 0, 0))",
            "fn f(x) = material(roughness: x)",
            "fn f(x) = group([x])",
            "fn f(x) = clamp(x, 0, 1)",
            "fn f(x) = { fn g(y) = y\n result g(x) }",
            "fn f(x) = nowhere(x)",
            "fn f(x) = lib.g(x)",
            "fn f(x) = min(x)",
            "fn f(x) = atan2(x, 1, 2)",
            "fn f(x) = sin(x: x)",
            "fn g(a) = a\nfn f(x) = g(x, cube(1))",
            "fn g(a) = a\nfn f(x) = g(x, x)",
            "fn g(a) = f(a)\nfn f(x) = g(x)",
            "fn f(cube) = cube + 1",
            "fn f(x) = { let cube = x\n result cube }",
        ] {
            assert!(!accepted(no), "{no}");
        }
        for h in PURE_BUILTINS {
            assert!(!is_head(h), "{h}");
        }
    }

    // ---- all of them at once
    /// A seeded generator of programs whose names collide on purpose: four names
    /// serve as shape `let`s, parameters and block locals, and the block-local
    /// `fn`s take the names of the shape's own.
    struct Gen(u64);
    impl Gen {
        fn below(&mut self, n: u64) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            (self.0 >> 20) % n
        }
        fn name(&mut self) -> &'static str {
            ["a", "b", "c", "k"][self.below(4) as usize]
        }
        /// An expression that calls the `fn`s `f0 .. f<fns>`, each of 2 arguments.
        fn expr(&mut self, depth: u32, fns: u64) -> String {
            if depth == 0 {
                return match self.below(4) {
                    0 => format!("{}", self.below(3)),
                    1 => "0.5".into(),
                    _ => self.name().into(),
                };
            }
            let (x, y) = (self.expr(depth - 1, fns), self.expr(depth - 1, fns));
            match self.below(10) {
                0 => format!("({x} + {y})"),
                1 => format!("({x} - {y})"),
                2 => format!("({x} * {y})"),
                3 => format!("({x} / (2 + {y}))"),
                4 => format!("max({x}, {y})"),
                5 => format!("atan2({x}, -{y})"),
                6 => {
                    let n = self.name();
                    format!("{{ let {n} = {x}\n result {y} }}")
                }
                _ if fns > 0 => format!("f{}({x}, {y})", self.below(fns)),
                _ => format!("({x} + {y})"),
            }
        }
        fn fn_decl(&mut self, i: u64, fns: u64) -> String {
            let (p, q) = [("a", "b"), ("b", "k"), ("k", "z"), ("y", "z")][self.below(4) as usize];
            format!("fn f{i}({p}, {q}) = {}", self.expr(3, fns))
        }
    }

    #[test]
    fn random_programs_agree_with_no_memo() {
        let (mut hits, mut verified) = (0, verified_calls());
        for seed in 1..=200u64 {
            let mut g = Gen(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15));
            let mut src = format!("{}\ns = shape {{\n param k = 2\n let a = {}\n let b = a * k\n let c = b + 1\n", g.fn_decl(0, 0), g.below(3));
            for i in 1..5 {
                src += &format!(" {}\n", g.fn_decl(i, i));
            }
            src += "}";
            // the steps: a call, possibly below a block that declares a `fn`, and
            // each operation that changes a memo table. Half of the steps repeat an
            // earlier call.
            let mut seen: Vec<String> = Vec::new();
            let steps: Vec<(u64, String, u64)> = (0..60)
                .map(|_| {
                    if !seen.is_empty() && g.below(2) == 0 {
                        let i = g.below(seen.len() as u64) as usize;
                        return (g.below(12), seen[i].clone(), g.below(4));
                    }
                    let call = g.expr(2, 5);
                    let call = match g.below(6) {
                        0 => {
                            let i = g.below(5);
                            format!("{{ {}\n result {call} }}", g.fn_decl(i, i))
                        }
                        _ => call,
                    };
                    seen.push(call.clone());
                    (g.below(12), call, g.below(4))
                })
                .collect();
            let run = |mode| {
                set_mode(mode);
                let mut e = env(&src);
                if mode == Mode::On {
                    e.memo_limits(usize::MAX / 2, 1);
                }
                let mut snap = e.memo_snapshot();
                let mut out = Vec::new();
                for (op, call, n) in &steps {
                    match op {
                        0 => e.seat("a", Val::Num(Num::int(*n as i64))),
                        1 => e.seat("a", Val::Num(Num::from(*n as f64))),
                        2 => e.unseat("b"),
                        3 => e.invalidate_moved_memos(&std::collections::HashSet::from(["a".to_string()])),
                        4 => snap = e.memo_snapshot(),
                        5 => e.memo_restore(snap.clone()),
                        _ => {}
                    }
                    out.push(eval(&mut e, call));
                }
                set_mode(Mode::On);
                (out, e.memo_hits())
            };
            let off = run(Mode::Off).0;
            let (on, h) = run(Mode::On);
            hits += h;
            for (i, (a, b)) in on.iter().zip(&off).enumerate() {
                assert_eq!(a, b, "seed {seed}, step {i} {:?} of\n{src}", steps[i]);
            }
            assert_eq!(run(Mode::Verify).0, off, "seed {seed}");
        }
        verified = verified_calls() - verified;
        assert!(hits > 500 && verified > 500, "{hits} hits, {verified} verified");
    }

    // ---- 7. memory
    #[test]
    fn the_kept_bytes_stay_under_the_limit() {
        let src = format!("s = shape {{\n let k = 3\n fn f(x) = x * k + {PAD}\n fn g(x) = x + {PAD}\n}}");
        let start = held_bytes();
        let mut a = env(&src);
        let mut b = env(&src);
        a.memo_limits(start + 40_000, 1);
        b.memo_limits(start + 40_000, 1);
        let mut peak = 0;
        for i in 0..400 {
            for e in [&mut a, &mut b] {
                let v = eval(e, &format!("f({i}) + g({i})"));
                assert_eq!(v, show(Ok(Val::Num(Num::int(4 * i)))));
                peak = peak.max(held_bytes() - start);
            }
        }
        assert!(peak <= 40_000 && peak > 20_000, "{peak}");
        drop((a, b));
        assert_eq!(held_bytes(), start, "a dropped environment gives its bytes back");
    }
}
