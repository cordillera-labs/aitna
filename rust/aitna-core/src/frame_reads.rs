//! Which places of the source read the frame law ([`crate::frame_law::axes`]) with no `up:`, and
//! with which direction: the evidence of `W-FRAME-JUMP` (`review/jump.rs`).
//!
//! A place is a call in a file: a `sweep`, a `bend`, a `linear … along`, a `frame` or a `pivot`, and an `@` on a path. The law
//! has two parts with a jump between them, so a place that reads both parts makes frames that
//! differ by a turn. With no sink open every entry point returns after one thread-local read.

use std::cell::RefCell;
use std::rc::Rc;

use crate::instance_records::{current_file, AuthoringFile};
use crate::token::Span;

/// What stands in the frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Sweep,
    Frame,
    Rail,
    /// The copies of a `linear(…) along path`.
    Row,
    /// A solid that a `bend` puts along a path.
    Bend,
    /// A `sweep` or a `bend` (`head`) with `up:`. The frame law is not read, but near `up:` the section turns fast.
    Stated {
        head: &'static str,
        up: [f64; 3],
        /// The share of the length where the section turns most in one step.
        at: f64,
        /// That turn, in degrees.
        turn: f64,
        /// A direction across the whole rail.
        fix: [f64; 3],
    },
}

/// One use of the law.
#[derive(Clone)]
pub struct Read {
    pub kind: Kind,
    pub file: Option<AuthoringFile>,
    pub span: Span,
    /// The unit direction of the rail or of the normal; for `Stated`, that of the fastest turn.
    pub t: [f64; 3],
    /// The directions that an `up:` must lie across: those of the whole rail.
    pub all: Rc<[[f64; 3]]>,
    /// The part of the reviewed shape that needs the value first.
    pub part: Option<String>,
}

thread_local! {
    static SINK: RefCell<Option<Vec<Read>>> = const { RefCell::new(None) };
    static PART: RefCell<Option<String>> = const { RefCell::new(None) };
}

/// Run `f` with a sink open, and return the reads in their order.
pub fn collect<R>(f: impl FnOnce() -> R) -> (R, Vec<Read>) {
    let saved = SINK.with(|s| s.borrow_mut().replace(Vec::new()));
    let out = f();
    let rows = SINK.with(|s| std::mem::replace(&mut *s.borrow_mut(), saved));
    (out, rows.unwrap_or_default())
}

pub(crate) fn note(kind: Kind, span: Span, t: [f64; 3]) {
    push(kind, span, t, || Rc::new([t]));
}

/// Note a sweep, a bend or a row with no `up:` along `pts`, which starts in the direction `t`.
pub(crate) fn note_along(kind: Kind, span: Span, t: [f64; 3], pts: &[[f64; 3]]) {
    push(kind, span, t, || crate::frame_law::rail_tangents(pts, [None; 2], &[]).into());
}

fn push(kind: Kind, span: Span, t: [f64; 3], all: impl FnOnce() -> Rc<[[f64; 3]]>) {
    SINK.with(|s| {
        if let Some(rows) = s.borrow_mut().as_mut() {
            let part = PART.with(|p| p.borrow().clone());
            rows.push(Read { kind, file: current_file(), span, t, all: all(), part });
        }
    });
}

/// Note a sweep or a bend with `up:`.
pub(crate) fn note_stated(head: &'static str, span: Span, pts: &[[f64; 3]], up: [f64; 3]) {
    if SINK.with(|s| s.borrow().is_some()) {
        if let Some((at, turn, t)) = crate::frame_law::fastest_turn(pts, up) {
            note(Kind::Stated { head, up, at, turn, fix: crate::frame_law::across(crate::frame_law::rail_tangents(pts, [None; 2], &[]).iter()).0 }, span, t);
        }
    }
}

/// Name the part whose value is evaluated while the guard lives.
pub(crate) fn part(name: &str) -> PartGuard {
    PartGuard(PART.with(|p| p.borrow_mut().replace(name.to_string())))
}

pub(crate) struct PartGuard(Option<String>);

impl Drop for PartGuard {
    fn drop(&mut self) {
        PART.with(|p| *p.borrow_mut() = self.0.take());
    }
}
