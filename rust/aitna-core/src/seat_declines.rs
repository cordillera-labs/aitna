//! The seat-decline side channel — the evidence `B-SEAT-APPROX` reads.
//!
//! The depth law (opsem §5, seat inset) computes an inset for a seat whose `by:`
//! port names a FLAT face on an analytic host. Where it cannot, the seat falls
//! back to origin-at-frame (§E) and the build says so with a `B-SEAT-APPROX`
//! advisory naming the CAUSE (`DECISIONS.md`, "§F.1 closed"). The geometry is
//! unchanged either way, so the decline is NOT on the IR wire: it is collected
//! here, exactly as the reference collects it on `graph.seat_declines`
//! (`evaluator.py`) and publishes it on `E.EVAL_SEAT_DECLINES`.
//!
//! Three rules of the reference are reproduced, because each one decides which
//! rows exist:
//!
//! * **Only a SEATING statement reports.** `_attach_mat` takes the report list
//!   from the `attach` loop and from the joint-as-mount loop, and from nowhere
//!   else. A stamping `by:` seat (`_stamp_frames`) and a distributed attach
//!   (`_distribute_attach`) call the same depth law with no list, so they
//!   decline silently. Here that is [`scope`]: only the two statement loops open
//!   one, so [`note`] is a no-op everywhere else.
//! * **Only the TOP-LEVEL shape reports.** `eval_assembly` publishes the graph of
//!   the shape it was asked for; an instanced sub-shape is evaluated through
//!   `eval_shape`, which never touches the process-global sink. Here that is the
//!   depth counter: [`enter`] is taken once per compile, and a scope opens only
//!   at depth 1.
//! * **Nothing collects unless a caller asks.** [`collect`] opens the sink; with
//!   no sink open every entry point below returns after one thread-local read.

use std::cell::{Cell, RefCell};

/// One declined seat: the part that seats, and the sentence naming why the depth
/// law declined. The reason is prose for an author — the geometry review grades
/// the PART, never the text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SeatDecline {
    pub part: String,
    pub reason: String,
}

thread_local! {
    /// The open sink, or `None` when no caller asked for the rows.
    static SINK: RefCell<Option<Vec<SeatDecline>>> = const { RefCell::new(None) };
    /// The compile nesting depth — 1 is the shape the caller asked for.
    static DEPTH: Cell<usize> = const { Cell::new(0) };
    /// The part whose seat is being solved right now, when it may report.
    static CURRENT: RefCell<Option<String>> = const { RefCell::new(None) };
}

/// Run `f` with a sink open, and return its rows in the order they were noted.
///
/// The sink is saved and restored, so a nested `collect` cannot lose an outer
/// caller's rows.
pub fn collect<R>(f: impl FnOnce() -> R) -> (R, Vec<SeatDecline>) {
    let saved = SINK.with(|s| s.borrow_mut().replace(Vec::new()));
    let out = f();
    let rows = SINK.with(|s| s.borrow_mut().take()).unwrap_or_default();
    SINK.with(|s| *s.borrow_mut() = saved);
    (out, rows)
}

/// Enter one compile. The returned guard leaves it on drop.
pub(crate) fn enter() -> DepthGuard {
    DEPTH.with(|d| d.set(d.get() + 1));
    DepthGuard
}

pub(crate) struct DepthGuard;

impl Drop for DepthGuard {
    fn drop(&mut self) {
        DEPTH.with(|d| d.set(d.get().saturating_sub(1)));
    }
}

/// Open the report scope for one seating statement on `part`. A decline noted
/// while the returned guard lives is attributed to `part`.
///
/// The scope stays SHUT unless a sink is open and this is the top-level compile
/// — the two rules above.
pub(crate) fn scope(part: &str) -> ReportScope {
    let open = SINK.with(|s| s.borrow().is_some()) && DEPTH.with(|d| d.get()) == 1;
    if open {
        CURRENT.with(|c| *c.borrow_mut() = Some(part.to_string()));
    }
    ReportScope { open }
}

pub(crate) struct ReportScope {
    open: bool,
}

impl Drop for ReportScope {
    fn drop(&mut self) {
        if self.open {
            CURRENT.with(|c| *c.borrow_mut() = None);
        }
    }
}

/// Note one decline. A no-op unless a [`scope`] is open.
pub(crate) fn note(reason: &str) {
    let Some(part) = CURRENT.with(|c| c.borrow().clone()) else {
        return;
    };
    SINK.with(|s| {
        if let Some(rows) = s.borrow_mut().as_mut() {
            rows.push(SeatDecline {
                part,
                reason: reason.to_string(),
            });
        }
    });
}
