//! Instance-context records — the OPT-IN debug overlay behind AF-14, ported from
//! `aitna/instance_records.py`.
//!
//! A distribution (`map count:n`, `place (ring …)`, `linear`, `grid`, `chain`,
//! `mirror`) stamps one authored body many times. The canonical IR names the
//! result — `heliostat_field::0__1__reflector` is a real part id — but it does not
//! say WHY that copy is where it is. An author who selects one generated mirror
//! wants three facts: the values the distribution bound to the closure binders, the
//! placement frame the distribution generated for that copy, and the arguments the
//! copy passed into the sub-shape.
//!
//! This module collects those three facts while the compile stamps. It is
//! compiler-internal scratch state: the SUPPORTED surface is
//! [`crate::compile::compile_static_recorded`], which returns an [`AssetIR`] whose
//! `instance_records` carry the overlay. Nothing collects unless a caller opens
//! [`collect`], so the default compile pays nothing and emits nothing.
//!
//! THE PATH LAW. One record is addressed by `path`, the string prefix that every
//! part of that copy carries. The path is a list of segments: a part statement
//! contributes its name, a distribution copy contributes its ordinal. [`join_path`]
//! reproduces the IR's own naming — a part segment ends in `::`, an ordinal joins
//! with `__` — so `heliostat_field::0__1` is the path of the copy whose parts are
//! `heliostat_field::0__1__foundation` and the rest. Nesting composes by
//! construction: the recursive sub-shape compile runs inside the enclosing copy's
//! scope, so its records extend that copy's path.
//!
//! A shape body is compiled more than once per build. `harvest_copy` re-enters the
//! sub-shape for its parts, `measure_copy_aabb` re-enters it again for a chain, and
//! `copy_ports` re-enters it for the port record. Records are therefore keyed by
//! path and the FIRST sighting wins. Two sightings of one path describe the same
//! copy, so this is de-duplication, not a choice. See `RESEARCH.md`, "One shape
//! body is evaluated SEVERAL times per build".

use std::cell::RefCell;
use std::collections::HashMap;

use crate::ir::{ArgBinding, BinderRec, InstanceRecord, RecordRef};
use crate::mat4::Mat4;

/// One path segment: a `part` statement's name, or a distribution copy's ordinal.
#[derive(Clone, Debug)]
enum Seg {
    Part(String),
    Ordinal(i64),
}

/// One build's records, in first-sighting order, keyed by path.
#[derive(Default)]
struct Collector {
    segments: Vec<Seg>,
    /// Path → index into `order`, so a second sighting of one path is dropped.
    seen: HashMap<String, usize>,
    order: Vec<InstanceRecord>,
    /// Part path prefix (`join_path` at [`part_scope`] open) → the part's seat
    /// host, body-local (`relations::seat_host_map`). [`copy_scope`] qualifies
    /// it into the record's `host` field.
    hosts: HashMap<String, String>,
}

thread_local! {
    /// The open collector stack. Empty when no caller asked for records — every
    /// entry point below returns immediately in that case, so the default compile
    /// pays one thread-local read per stamp.
    static ACTIVE: RefCell<Vec<Collector>> = const { RefCell::new(Vec::new()) };

    /// The AUTHORING FILE stack — see [`push_file`].
    static FILES: RefCell<Vec<AuthoringFile>> = const { RefCell::new(Vec::new()) };
}

/// The file the expressions now being evaluated are authored in: its source text,
/// and the path a record reports.
///
/// The reference reads both off the evaluating `Env` (`Env.source_path`), which is
/// NULL for a shape body and the module's own path for an imported `fn` running in
/// its module's file scope (`evaluator.py`, `Env(..., source_path=mod.path)`). A
/// distribution inside an imported `fn` therefore records spans measured against
/// the MODULE's text and carries the module's path.
#[derive(Clone, Debug)]
pub(crate) struct AuthoringFile {
    pub src: std::rc::Rc<str>,
    pub path: Option<std::rc::Rc<str>>,
}

/// The scope of one authoring file — see [`push_file`].
pub(crate) struct FileScope;

/// Name the file the expressions evaluated under this scope are authored in. The
/// compile entry pushes the shape's own file with a NULL path; an imported `fn`
/// call pushes its module's text and path on top.
pub(crate) fn push_file(src: &str, path: Option<&str>) -> FileScope {
    FILES.with(|f| {
        f.borrow_mut().push(AuthoringFile {
            src: crate::source_text::shared(src),
            path: path.map(std::rc::Rc::from),
        })
    });
    FileScope
}

impl Drop for FileScope {
    fn drop(&mut self) {
        FILES.with(|f| {
            f.borrow_mut().pop();
        });
    }
}

/// The innermost open authoring file, or `None` outside every compile.
pub(crate) fn current_file() -> Option<AuthoringFile> {
    FILES.with(|f| f.borrow().last().cloned())
}

/// True when a caller has an open collector.
pub(crate) fn active() -> bool {
    ACTIVE.with(|a| !a.borrow().is_empty())
}

/// Run `f`, and discard each record it makes: the twin of the reference's
/// `instance_records.suspended`. A `finish (faces from w)` evaluates `w` to name
/// its faces and builds no part, so the copies in `w` are not copies of the model.
pub(crate) fn suspended<T>(f: impl FnOnce() -> T) -> T {
    if active() {
        collect(f).0
    } else {
        f()
    }
}

/// Run `f` with a collector open, and return its result with the records the
/// build collected, in first-sighting order. Mirrors the reference's
/// `instance_records.collect()` context manager.
pub fn collect<T>(f: impl FnOnce() -> T) -> (T, Vec<InstanceRecord>) {
    ACTIVE.with(|a| a.borrow_mut().push(Collector::default()));
    let out = f();
    let recs = ACTIVE.with(|a| {
        a.borrow_mut()
            .pop()
            .map(|c| c.order)
            .unwrap_or_default()
    });
    (out, recs)
}

/// The segment list as the part-name prefix the compile gives this copy.
///
/// A part segment appends `<name>::`; an ordinal appends `<idx>`. Both take a
/// `__` separator, except directly after a part segment's `::`.
fn join_path(segments: &[Seg]) -> String {
    let mut out = String::new();
    for seg in segments {
        if !out.is_empty() && !out.ends_with("::") {
            out.push_str("__");
        }
        match seg {
            Seg::Part(name) => {
                out.push_str(name);
                out.push_str("::");
            }
            Seg::Ordinal(i) => out.push_str(&i.to_string()),
        }
    }
    out
}

/// The `Mat4` as the `(origin, right, up, normal)` axis tuple a record carries.
/// Same column law as the reference's `_frame_value` / `_frame_axes`.
pub(crate) fn frame_axes(m: &Mat4) -> [[f64; 3]; 4] {
    let m = &m.m;
    [
        [m[3], m[7], m[11]],  // origin (col 3)
        [m[0], m[4], m[8]],   // right  (col 0)
        [m[1], m[5], m[9]],   // up     (col 1)
        [m[2], m[6], m[10]],  // normal (col 2)
    ]
}

/// Everything a distribution knows about a copy BEFORE the copy's body runs.
/// [`copy_scope`] turns one of these into the record's provider half.
#[derive(Clone, Debug, Default)]
pub(crate) struct Provider {
    pub provider: Option<String>,
    pub provider_source_ref: Option<RecordRef>,
    pub frames_provider: Option<String>,
    pub frames_source_ref: Option<RecordRef>,
    pub count: i64,
    pub frame_placed: bool,
    pub binders: Vec<BinderRec>,
    /// The placement frame this copy was laid on, or `None` where the provider
    /// folds (`chain`) or reflects (`mirror`) instead of laying frames down.
    pub frame: Option<[[f64; 3]; 4]>,
}

/// The scope of one `part` statement — see [`part_scope`].
pub(crate) struct PartScope {
    saved: Option<Vec<Seg>>,
}

/// Evaluate one `part` statement under `name`.
///
/// A part statement is the ROOT of its own path inside the shape instance that
/// declares it. So the scope keeps the segments up to the innermost open copy and
/// drops any trailing part segment: a part evaluated on demand from inside another
/// part's expression still files its copies under its OWN name.
/// `host` is the part's seat host in its OWN body (the caller resolves it with
/// `relations::seat_host_map`). The collector files it under the part path so
/// [`copy_scope`] can stamp the qualified id on each record.
pub(crate) fn part_scope(name: &str, host: Option<&str>) -> PartScope {
    if !active() {
        return PartScope { saved: None };
    }
    ACTIVE.with(|a| {
        let mut a = a.borrow_mut();
        let c = a.last_mut().expect("a collector is open");
        let saved = c.segments.clone();
        let mut keep = saved.len();
        while keep > 0 && matches!(saved[keep - 1], Seg::Part(_)) {
            keep -= 1;
        }
        let mut next = saved[..keep].to_vec();
        next.push(Seg::Part(name.to_string()));
        c.segments = next;
        if let Some(h) = host {
            let key = join_path(&c.segments);
            c.hosts.entry(key).or_insert_with(|| h.to_string());
        }
        PartScope { saved: Some(saved) }
    })
}

/// The innermost part segment's seat host, as a graph-local part id.
///
/// The host name is body-local, so its full id takes the prefix of the
/// enclosing copy path: segments before the innermost part segment, joined by
/// the path law. `None` when no part segment is open or the part recorded no
/// host. Mirrors the reference's `_qualified_host`.
fn qualified_host(c: &Collector) -> Option<String> {
    let k = c
        .segments
        .iter()
        .rposition(|s| matches!(s, Seg::Part(_)))?;
    let host = c.hosts.get(&join_path(&c.segments[..k + 1]))?;
    let mut segs = c.segments[..k].to_vec();
    segs.push(Seg::Part(host.clone()));
    Some(join_path(&segs).trim_end_matches(':').to_string())
}

impl Drop for PartScope {
    fn drop(&mut self) {
        let Some(saved) = self.saved.take() else { return };
        ACTIVE.with(|a| {
            if let Some(c) = a.borrow_mut().last_mut() {
                c.segments = saved;
            }
        });
    }
}

/// The scope of one distribution copy — see [`copy_scope`].
pub(crate) struct CopyScope {
    path: Option<String>,
}


/// Open copy `ordinal` of a distribution. `provider` carries the fields the
/// distribution knows before the body runs. The record is created on the FIRST
/// sighting of the path; a later sighting reuses it untouched.
pub(crate) fn copy_scope(ordinal: i64, provider: Provider) -> CopyScope {
    if !active() {
        return CopyScope { path: None };
    }
    ACTIVE.with(|a| {
        let mut a = a.borrow_mut();
        let c = a.last_mut().expect("a collector is open");
        c.segments.push(Seg::Ordinal(ordinal));
        let path = join_path(&c.segments);
        if !c.seen.contains_key(&path) {
            let parent = join_path(&c.segments[..c.segments.len() - 1]);
            let parent = parent.trim_end_matches(':').to_string();
            let host = qualified_host(c);
            let frame = provider.frame;
            c.seen.insert(path.clone(), c.order.len());
            c.order.push(InstanceRecord {
                path: path.clone(),
                parent_path: (!parent.is_empty()).then_some(parent),
                host,
                provider: provider.provider,
                frames_provider: provider.frames_provider,
                ordinal,
                count: provider.count,
                frame_placed: provider.frame_placed,
                binders: provider.binders,
                frame_origin: frame.map(|f| f[0].to_vec()),
                frame_right: frame.map(|f| f[1].to_vec()),
                frame_up: frame.map(|f| f[2].to_vec()),
                frame_normal: frame.map(|f| f[3].to_vec()),
                placement_origin: None,
                placement_right: None,
                placement_up: None,
                placement_normal: None,
                callee: None,
                call_args: Vec::new(),
                source_ref: provider.provider_source_ref,
                frames_source_ref: provider.frames_source_ref,
                call_source_ref: None,
            });
        }
        CopyScope { path: Some(path) }
    })
}

impl Drop for CopyScope {
    fn drop(&mut self) {
        if self.path.is_none() {
            return;
        }
        ACTIVE.with(|a| {
            if let Some(c) = a.borrow_mut().last_mut() {
                c.segments.pop();
            }
        });
    }
}

/// Record the sub-shape call the innermost open copy instances. A call outside
/// every distribution records nothing — the IR already names it.
pub(crate) fn note_call(
    callee: &str,
    span: Option<RecordRef>,
    args: Vec<ArgBinding>,
) {
    if !active() {
        return;
    }
    ACTIVE.with(|a| {
        let mut a = a.borrow_mut();
        let c = a.last_mut().expect("a collector is open");
        if !matches!(c.segments.last(), Some(Seg::Ordinal(_))) {
            return;
        }
        let path = join_path(&c.segments);
        let Some(&i) = c.seen.get(&path) else { return };
        let rec = &mut c.order[i];
        if rec.callee.is_some() {
            return;
        }
        rec.callee = Some(callee.to_string());
        rec.call_args = args;
        rec.call_source_ref = span;
    });
}

/// The pose the distribution applied to the INNERMOST open copy (identity when
/// the closure placed itself from its `Frame` binder). First write wins, like
/// every other field of the record, so the site that knows the seat-adjusted pose
/// may write it before the site that knows only the layout frame.
pub(crate) fn set_placement(placement: [[f64; 3]; 4]) {
    if !active() {
        return;
    }
    ACTIVE.with(|a| {
        let mut a = a.borrow_mut();
        let c = a.last_mut().expect("a collector is open");
        if !matches!(c.segments.last(), Some(Seg::Ordinal(_))) {
            return;
        }
        let path = join_path(&c.segments);
        let Some(&i) = c.seen.get(&path) else { return };
        let rec = &mut c.order[i];
        if rec.placement_origin.is_some() {
            return;
        }
        rec.placement_origin = Some(placement[0].to_vec());
        rec.placement_right = Some(placement[1].to_vec());
        rec.placement_up = Some(placement[2].to_vec());
        rec.placement_normal = Some(placement[3].to_vec());
    });
}

/// The binders as this copy sees them, under the ordinal law (`DECISIONS.md`,
/// "The closure binder names what the PROVIDER supplies"): a `Frame` binder takes
/// the placement frame, every other binder takes the ordinal. Mirrors
/// `_bind_stamp_params`, which does the binding.
///
/// `sort` reports what the AUTHOR declared, and is null on an unannotated binder.
/// It does NOT report `Index` for the ordinal: minting the ordinal's sort is the
/// ordinal law's own implementation, and a record may not claim a type the front
/// ends do not yet give.
pub(crate) fn binders(params: &[(String, Option<String>)], idx: i64) -> Vec<BinderRec> {
    params
        .iter()
        .map(|(name, sort)| {
            if sort.as_deref() == Some("Frame") {
                BinderRec {
                    name: name.clone(),
                    sort: Some("Frame".into()),
                    role: "frame".into(),
                    value: None,
                }
            } else {
                BinderRec {
                    name: name.clone(),
                    sort: sort.clone(),
                    role: "ordinal".into(),
                    value: Some(idx as f64),
                }
            }
        })
        .collect()
}

/// One AST span as the record's provenance, mapped codepoint-exact against the
/// authoring file's text, and carrying that file's path. `name` is null where the
/// datum names no head.
pub(crate) fn record_ref(
    file: &AuthoringFile,
    span: crate::token::Span,
    kind: &str,
    name: Option<&str>,
) -> RecordRef {
    let src = &file.src;
    let (line, col) = crate::compile::byte_to_linecol(src, span.start);
    let (end_line, end_col) = crate::compile::byte_to_linecol(src, span.end);
    RecordRef {
        path: file.path.as_ref().map(|p| p.replace('\\', "/")),
        line,
        col,
        end_line,
        end_col,
        kind: kind.to_string(),
        name: name.map(str::to_string),
    }
}
