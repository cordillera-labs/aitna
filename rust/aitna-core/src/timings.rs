//! Stage timings of the build pipeline — step 0 of the live-edit pipeline plan
//! (`agent-plans/2026-10-22-live-edit-pipeline.md` §4 step 1).
//!
//! This module is the ONE definition of each stage. The CLI (`aitna export glb
//! --timings`, `aitna review --timings`) and the wasm boundary (the `timings`
//! field of the IDE's envelopes) read the same record, because the spans sit in
//! the code that runs each stage, not in a driver.
//!
//! # The model
//!
//! A [`collect`] call opens a recorder on the current thread and runs a
//! closure. Inside it, a [`span`] guard marks one run of one [`Stage`]. When no
//! recorder is open, a span costs one thread-local read and records nothing, so
//! a caller that does not ask for timings pays nothing measurable and gets the
//! same output.
//!
//! Spans nest. The record keeps the SELF time of each span: its own wall time
//! minus the wall time of the spans inside it. So the stage totals add up to
//! the time that the spans cover, with no double count. Two consequences:
//!
//! - A stage that runs inside another stage counts for itself. The `realize`
//!   call inside the review (`review::review` realizes each part again) counts
//!   as `realize`, not as `review`.
//! - A stage that re-enters itself (the compile of a sub-shape inside the
//!   compile of its parent) counts once in `calls`: a call is an ENTRY to a
//!   stage that is not already open.
//!
//! # Determinism
//!
//! The record reads a clock, and no output of the pipeline reads the record.
//! The GLB bytes, the wire IR and every envelope field other than the timings
//! themselves are the same with and without a recorder.
//!
//! # The clock
//!
//! `std::time::Instant` panics on `wasm32-unknown-unknown`, so the core does
//! not choose the clock. The caller passes a [`Clock`]: [`native_clock`] on a
//! native host, and `performance.now()` through `aitna-wasm` in the browser.

use std::cell::RefCell;

/// One stage of the build pipeline. The order of [`Stage::ALL`] is the order
/// in which a build runs them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    /// Lex and parse a source text to the AST: [`crate::parse`]. An imported
    /// module's parse counts here too.
    Parse,
    /// The static checker: [`crate::checker::check`] (the AST-shape rules) and
    /// [`crate::sem::check_full_src`] (names, sorts, units, imports). The GLB
    /// export does not run it; the IDE runs it before it asks for a build.
    Check,
    /// Evaluate and lower: [`crate::compile::compile_static_with_params`],
    /// source to the asset IR. The lowering to f64 has no boundary of its own:
    /// each number carries its f64 beside its exact value from the moment the
    /// evaluator makes it (`exactnum::Num`).
    Evaluate,
    /// Mesh one part: [`crate::realize::realize_value`], the IR `geo` tree to
    /// a triangle mesh (the CSG kernel included). A driver labels the span
    /// with the part id.
    Realize,
    /// The SDF mesher inside a realize: [`crate::sdf`]'s `close`, `smin` and
    /// `offset` (`weld … fillet:`, `smoothmin`, closed-solid `offset`).
    Sdf,
    /// Resolve the finish manifest onto the realized meshes:
    /// [`crate::finish::apply_finishes`] — the selectors, the material slots
    /// and the slot of each triangle. No raster is made here.
    Finish,
    /// Make the rasters of one material: the per-texel atlas bake of a solid
    /// slot and the tile bake of a texture channel, with the PNG encode. In
    /// `aitna-wasm`'s GLB writer; the span label is the slot name, with the
    /// prefix `atlas:` for the per-texel atlas bake.
    Bake,
    /// Sample the animation: [`crate::anim`]'s `bake_clip`,
    /// `bake_named_clips`, `bake_material_clips` and `channel_tracks`. Each of
    /// them compiles the shape again per key, so their compile time counts as
    /// [`Stage::Evaluate`].
    Animate,
    /// Assemble the GLB document: buffers, accessors, nodes, the animation
    /// channels and the JSON chunk. In `aitna-wasm`'s `build_glb`, with the
    /// bakes inside it taken out. The snapshot of the direct viewport
    /// (`realize/three.rs`) counts here too.
    GlbWrite,
    /// The build-time geometry review:
    /// [`crate::review::review`]. The part realize inside it counts as
    /// [`Stage::Realize`].
    Review,
}

impl Stage {
    /// Every stage, in pipeline order.
    pub const ALL: [Stage; 10] = [
        Stage::Parse,
        Stage::Check,
        Stage::Evaluate,
        Stage::Realize,
        Stage::Sdf,
        Stage::Finish,
        Stage::Bake,
        Stage::Animate,
        Stage::GlbWrite,
        Stage::Review,
    ];

    /// The record key of the stage.
    pub fn name(self) -> &'static str {
        match self {
            Stage::Parse => "parse",
            Stage::Check => "check",
            Stage::Evaluate => "evaluate",
            Stage::Realize => "realize",
            Stage::Sdf => "sdf",
            Stage::Finish => "finish",
            Stage::Bake => "bake",
            Stage::Animate => "animate",
            Stage::GlbWrite => "glb_write",
            Stage::Review => "review",
        }
    }

    fn index(self) -> usize {
        Stage::ALL
            .iter()
            .position(|s| *s == self)
            .expect("every stage is in ALL")
    }
}

/// A monotonic clock in milliseconds. Only differences are read.
pub type Clock = fn() -> f64;

/// The native clock: milliseconds since the first call, from
/// `std::time::Instant`. It does not exist on wasm32, where `Instant` panics.
#[cfg(not(target_arch = "wasm32"))]
pub fn native_clock() -> f64 {
    use std::sync::OnceLock;
    use std::time::Instant;
    static EPOCH: OnceLock<Instant> = OnceLock::new();
    EPOCH.get_or_init(Instant::now).elapsed().as_secs_f64() * 1000.0
}

/// One labelled span: a part's realize or a material's bake.
#[derive(Clone, Debug, PartialEq)]
pub struct Labelled {
    pub stage: Stage,
    pub label: String,
    /// The wall time of the span, the spans inside it included.
    pub ms: f64,
    /// [`Labelled::ms`] minus the spans inside it.
    pub self_ms: f64,
}

/// The record of one [`collect`].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Timings {
    /// The wall time of the whole closure.
    pub total_ms: f64,
    /// The self time of each stage, in [`Stage::ALL`] order.
    pub self_ms: [f64; 10],
    /// The entries to each stage (see the module doc), in [`Stage::ALL`] order.
    pub calls: [u32; 10],
    /// The labelled spans, in the order in which they closed.
    pub labelled: Vec<Labelled>,
    /// How the joint rests at the values of a channel were made ([`JointRests`]).
    pub joint_rests: JointRests,
    /// How the build session made its part meshes ([`MeshCache`]).
    pub mesh_cache: MeshCache,
}

/// The parts that a build session took from its mesh cache, and the parts that it
/// realized. Both are 0 where no cache is in use (the CLI, the one-call entries).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MeshCache {
    pub hits: u32,
    pub misses: u32,
}

/// The two paths of [`crate::compile::joint_rests`]. `alone` is the number to
/// watch: each one is a whole compile.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct JointRests {
    /// The values that came from a compile that another value needed.
    pub shared: u32,
    /// The values that cost a compile.
    pub alone: u32,
    /// The compiles of `alone` that had a shape without the parts that no joint needs.
    pub reduced: u32,
}

impl Timings {
    /// The self time of one stage.
    pub fn stage_ms(&self, s: Stage) -> f64 {
        self.self_ms[s.index()]
    }

    /// The entries to one stage.
    pub fn stage_calls(&self, s: Stage) -> u32 {
        self.calls[s.index()]
    }

    /// The time inside the closure that no span covers: the driver's own work
    /// (envelope JSON, argument decode, the copy across the wasm boundary).
    pub fn unstaged_ms(&self) -> f64 {
        (self.total_ms - self.self_ms.iter().sum::<f64>()).max(0.0)
    }

    /// The machine-readable record:
    ///
    /// ```json
    /// { "aitna_timings": 1, "total_ms": 12.3, "unstaged_ms": 0.4,
    ///   "stages": [ { "stage": "parse", "ms": 0.2, "calls": 1 }, … ],
    ///   "spans": [ { "stage": "realize", "label": "body", "ms": 3.1, "self_ms": 3.1 }, … ],
    ///   "joint_rests": { "shared": 47, "alone": 1, "reduced": 0 },
    ///   "mesh_cache": { "hits": 34, "misses": 1 } }
    /// ```
    ///
    /// `stages` lists EVERY stage in pipeline order; `calls: 0` says that the
    /// stage did not run. Times are milliseconds, rounded to the microsecond.
    pub fn to_json(&self) -> serde_json::Value {
        let r = |v: f64| (v * 1000.0).round() / 1000.0;
        serde_json::json!({
            "aitna_timings": 1,
            "total_ms": r(self.total_ms),
            "unstaged_ms": r(self.unstaged_ms()),
            "stages": Stage::ALL.iter().map(|s| serde_json::json!({
                "stage": s.name(),
                "ms": r(self.stage_ms(*s)),
                "calls": self.stage_calls(*s),
            })).collect::<Vec<_>>(),
            "spans": self.labelled.iter().map(|l| serde_json::json!({
                "stage": l.stage.name(),
                "label": l.label,
                "ms": r(l.ms),
                "self_ms": r(l.self_ms),
            })).collect::<Vec<_>>(),
            "joint_rests": { "shared": self.joint_rests.shared, "alone": self.joint_rests.alone, "reduced": self.joint_rests.reduced },
            "mesh_cache": { "hits": self.mesh_cache.hits, "misses": self.mesh_cache.misses },
        })
    }
}

struct Open {
    stage: Stage,
    label: Option<String>,
    start: f64,
    /// The wall time of the spans that closed inside this one.
    inner: f64,
    /// True when the same stage was already open below this span.
    reentry: bool,
}

struct Recorder {
    clock: Clock,
    stack: Vec<Open>,
    out: Timings,
    /// Called the first time each stage opens (see [`collect_observed`]).
    on_first: Option<fn(Stage)>,
}

thread_local! {
    static REC: RefCell<Option<Recorder>> = const { RefCell::new(None) };
}

/// Run `f` with a recorder open on this thread and return its result with the
/// record. A `collect` inside another one gets its own record; the outer one
/// sees the inner closure as time inside whatever span is open around it.
pub fn collect<R>(clock: Clock, f: impl FnOnce() -> R) -> (R, Timings) {
    collect_inner(clock, None, f)
}

/// [`collect`], and call `on_first(stage)` the first time each stage opens:
/// at most once per stage. A caller that can be killed before the record is
/// complete (the corpus report kills a build at its time limit) learns from it
/// which stages the build reached. The hook must not open a span.
///
/// A [`collect`] inside this one keeps the hook, so a driver that opens its own
/// recorder (`aitna-wasm`'s realize entries) is observed too. The inner record
/// starts with no calls, so the hook can see a stage once per record; a hook
/// that wants one call per stage keeps its own set.
pub fn collect_observed<R>(
    clock: Clock,
    on_first: fn(Stage),
    f: impl FnOnce() -> R,
) -> (R, Timings) {
    collect_inner(clock, Some(on_first), f)
}

fn collect_inner<R>(
    clock: Clock,
    on_first: Option<fn(Stage)>,
    f: impl FnOnce() -> R,
) -> (R, Timings) {
    let start = clock();
    let on_first =
        on_first.or_else(|| REC.with(|r| r.borrow().as_ref().and_then(|rec| rec.on_first)));
    let outer = REC.with(|r| {
        r.borrow_mut().replace(Recorder {
            clock,
            stack: Vec::new(),
            out: Timings::default(),
            on_first,
        })
    });
    // The restore runs on unwind too, so a panic inside `f` that a caller
    // catches does not leave a recorder open.
    struct Restore(Option<Option<Recorder>>);
    impl Drop for Restore {
        fn drop(&mut self) {
            if let Some(outer) = self.0.take() {
                REC.with(|r| *r.borrow_mut() = outer);
            }
        }
    }
    let mut restore = Restore(Some(outer));
    let value = f();
    let rec = REC.with(|r| r.borrow_mut().take());
    REC.with(|r| *r.borrow_mut() = restore.0.take().expect("set above"));
    let mut out = rec.map(|r| r.out).unwrap_or_default();
    out.total_ms = clock() - start;
    (value, out)
}

/// True when a recorder is open on this thread.
pub fn active() -> bool {
    REC.with(|r| r.borrow().is_some())
}

/// The compile that [`note_joint_rests`] counted had a reduced shape.
pub(crate) fn note_reduced() {
    REC.with(|r| {
        if let Some(rec) = r.borrow_mut().as_mut() {
            rec.out.joint_rests.reduced += 1;
        }
    });
}

/// Count one compile of [`crate::compile::joint_rests`] that served `values`
/// values.
pub(crate) fn note_joint_rests(values: usize) {
    REC.with(|r| {
        if let Some(rec) = r.borrow_mut().as_mut() {
            rec.out.joint_rests.alone += 1;
            rec.out.joint_rests.shared += values as u32 - 1;
        }
    });
}

/// Count one part that a build session took from its mesh cache, or realized.
pub fn note_mesh_cache(hit: bool) {
    REC.with(|r| {
        if let Some(rec) = r.borrow_mut().as_mut() {
            let c = &mut rec.out.mesh_cache;
            *(if hit { &mut c.hits } else { &mut c.misses }) += 1;
        }
    });
}

/// The guard of one span. The span closes when the guard drops.
#[must_use = "a span closes when its guard drops"]
pub struct Span {
    /// The stack depth of this span, or `None` when no recorder was open.
    depth: Option<usize>,
}

/// Open an unlabelled span of `stage`.
pub fn span(stage: Stage) -> Span {
    open(stage, None::<fn() -> String>)
}

/// Open a span of `stage` labelled by `label()`. The label is computed only
/// when a recorder is open.
pub fn span_labelled(stage: Stage, label: impl FnOnce() -> String) -> Span {
    open(stage, Some(label))
}

fn open(stage: Stage, label: Option<impl FnOnce() -> String>) -> Span {
    REC.with(|r| {
        let mut r = r.borrow_mut();
        let Some(rec) = r.as_mut() else {
            return Span { depth: None };
        };
        let reentry = rec.stack.iter().any(|o| o.stage == stage);
        if let Some(hook) = rec.on_first {
            // `calls` counts closed entries, so a stage with no call and no open
            // span has not opened before.
            if rec.out.calls[stage.index()] == 0 && !reentry {
                hook(stage);
            }
        }
        let depth = rec.stack.len();
        let start = (rec.clock)();
        rec.stack.push(Open {
            stage,
            label: label.map(|l| l()),
            start,
            inner: 0.0,
            reentry,
        });
        Span { depth: Some(depth) }
    })
}

impl Drop for Span {
    fn drop(&mut self) {
        let Some(depth) = self.depth else {
            return;
        };
        REC.with(|r| {
            let mut r = r.borrow_mut();
            let Some(rec) = r.as_mut() else {
                return;
            };
            // Close every span above this one too: a guard that was leaked
            // (`mem::forget`) must not leave the stack wrong for the rest.
            while rec.stack.len() > depth {
                let o = rec.stack.pop().expect("len > depth");
                let now = (rec.clock)();
                let ms = now - o.start;
                let self_ms = (ms - o.inner).max(0.0);
                let i = o.stage.index();
                rec.out.self_ms[i] += self_ms;
                if !o.reentry {
                    rec.out.calls[i] += 1;
                }
                if let Some(label) = o.label {
                    rec.out.labelled.push(Labelled {
                        stage: o.stage,
                        label,
                        ms,
                        self_ms,
                    });
                }
                if let Some(parent) = rec.stack.last_mut() {
                    parent.inner += ms;
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    thread_local! {
        static NOW: Cell<f64> = const { Cell::new(0.0) };
    }
    fn fake() -> f64 {
        NOW.with(|n| n.get())
    }
    fn advance(ms: f64) {
        NOW.with(|n| n.set(n.get() + ms));
    }

    #[test]
    fn no_recorder_records_nothing() {
        assert!(!active());
        let s = span(Stage::Parse);
        assert!(s.depth.is_none());
    }

    #[test]
    fn self_time_excludes_inner_spans_and_reentry_counts_once() {
        let ((), t) = collect(fake, || {
            let _e = span(Stage::Evaluate);
            advance(2.0);
            {
                let _inner = span(Stage::Evaluate); // a sub-shape compile
                advance(3.0);
                {
                    let _p = span(Stage::Parse); // an import
                    advance(1.0);
                }
            }
            {
                let _r = span_labelled(Stage::Realize, || "body".into());
                advance(4.0);
            }
        });
        assert_eq!(t.total_ms, 10.0);
        assert_eq!(t.stage_ms(Stage::Evaluate), 5.0);
        assert_eq!(t.stage_ms(Stage::Parse), 1.0);
        assert_eq!(t.stage_ms(Stage::Realize), 4.0);
        assert_eq!(t.stage_calls(Stage::Evaluate), 1);
        assert_eq!(t.stage_calls(Stage::Bake), 0);
        assert_eq!(t.unstaged_ms(), 0.0);
        assert_eq!(t.labelled.len(), 1);
        assert_eq!(t.labelled[0].label, "body");
        assert!(!active());
    }

    thread_local! {
        static SEEN: RefCell<Vec<Stage>> = const { RefCell::new(Vec::new()) };
    }
    fn note(s: Stage) {
        SEEN.with(|v| v.borrow_mut().push(s));
    }

    #[test]
    fn the_observer_sees_each_first_open_and_survives_a_nested_collect() {
        let ((), _) = collect_observed(fake, note, || {
            {
                let _a = span(Stage::Parse);
            }
            {
                let _b = span(Stage::Parse);
            }
            let ((), inner) = collect(fake, || {
                let _r = span(Stage::Realize);
                let _s = span(Stage::Sdf);
            });
            assert_eq!(inner.stage_calls(Stage::Sdf), 1);
        });
        SEEN.with(|v| assert_eq!(*v.borrow(), vec![Stage::Parse, Stage::Realize, Stage::Sdf]));
    }

    #[test]
    fn a_caught_panic_closes_its_spans_and_the_recorder() {
        let (caught, t) = collect(fake, || {
            std::panic::catch_unwind(|| {
                let _s = span(Stage::Realize);
                advance(1.0);
                panic!("boom");
            })
            .is_err()
        });
        assert!(caught);
        assert_eq!(t.stage_calls(Stage::Realize), 1);
        assert!(!active());
    }
}
