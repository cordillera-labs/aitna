//! The realized shapes of a review, shared by the reviews that belong together.
//!
//! The review of a program builds many models: the design, each other option of a pick, and
//! each size of a `W-CLASH` sweep. Most parts are equal in all of them. [`Shapes`] realizes
//! an equal part one time, on as many threads as the machine has. The mesh of a part is a
//! function of its geo, so the rows of a review and their order do not depend on it.

use std::sync::{Arc, Mutex, OnceLock};

use serde_json::Value;

use super::solids::{Asked, Solid};
use crate::csg::Crossing;
use crate::geo::Curve;
use crate::realize::Mesh;

/// The most bytes of meshes that stay. A shape over the limit is realized each time.
pub(super) const CAP: usize = 256 << 20;

/// What the review reads of a mesh. A `Mesh` holds exact texture maps, which cannot go to another
/// thread. The rules read the numbers of a map.
struct Bare {
    pos: Vec<crate::mat4::Vec3>,
    tris: Vec<[u32; 3]>,
    prov: Vec<u32>,
    /// A list of materials, and the weight of an array, go by the copy.
    copies: Vec<(u32, u32)>,
    /// `Mesh::tex` and the numbers of `Mesh::tex_maps`, for the grain of a wood.
    tex: (Vec<u32>, Vec<[f64; 16]>),
}

/// One realized shape, and what the realizer noted on the way.
#[derive(Default)]
pub(super) struct Made {
    /// The mesh, or no mesh. `Err` is the refusal of the realizer.
    mesh: Option<Result<Option<Bare>, String>>,
    /// The chord error of each triangle (`contact.rs`), which needs the smooth surfaces of the mesh.
    pub chords: Arc<[f64]>,
    /// The deepest crossing of the result and of each operand of the kernel's own making.
    pub crossing: Option<Crossing>,
    pub wide_cut: Option<crate::bevel::WideCut>,
    pub narrow_cut: Option<crate::bevel::NarrowCut>,
    pub missed: Option<(usize, usize)>,
    pub merged_sweep: bool,
}

impl Made {
    /// `None` is a panic of the realizer.
    pub fn mesh(&self) -> Option<Result<Option<Mesh>, String>> {
        let copy = |b: &Bare| {
            let mut m = Mesh { pos: b.pos.clone(), tris: b.tris.clone(), copies: b.copies.clone(), ..Mesh::default() };
            m.tex = b.tex.0.clone();
            m.tex_maps = b.tex.1.iter().map(|&t| crate::mat4::Mat4::of(t)).collect();
            m.set_prov(b.prov.clone());
            m
        };
        self.mesh.as_ref().map(|r| r.as_ref().map(|m| m.as_ref().map(copy)).map_err(String::clone))
    }

    fn bytes(&self) -> usize {
        match &self.mesh {
            Some(Ok(Some(b))) => {
                24 * b.pos.len() + 12 * b.tris.len() + 4 * b.prov.len() + 8 * b.copies.len() + 8 * self.chords.len()
                    + 4 * b.tex.0.len() + 128 * b.tex.1.len()
            }
            _ => 0,
        }
    }
}

type Key = (Vec<u8>, bool);

/// See the module docs.
#[derive(Default)]
pub struct Shapes {
    /// Sorted by the key: a map is 2 kB more in the browser build.
    known: Mutex<Vec<(Key, Arc<OnceLock<Made>>)>>,
    pub(super) bytes: Mutex<usize>,
    /// `review/solids.rs`: each solid with the fingerprint of its mesh, and the measures
    /// of two of them, sorted.
    pub(super) solids: Mutex<Vec<(u64, Arc<Solid>)>>,
    pub(super) asked: Mutex<Vec<(Asked, f64)>>,
    /// The answers of [`Shapes::loft_crosses`].
    lofts: Mutex<Vec<(Vec<u8>, Option<bool>)>>,
}

impl Shapes {
    /// The shape of `geo` with the exact `curves` of its paths, which make its smooth surfaces and so its chord
    /// errors. With `measure` it has the crossing, which takes longer to find.
    pub(super) fn get(&self, geo: &Value, curves: &[Curve], measure: bool) -> Arc<OnceLock<Made>> {
        let mut key = (crate::realize::shape_key(1.0, geo, curves), true);
        let cell = {
            let mut known = self.known.lock().unwrap();
            let find = |known: &[(Key, Arc<OnceLock<Made>>)], key: &Key| known.binary_search_by(|e| e.0.cmp(key));
            if !measure && !find(&known, &key).is_ok_and(|at| known[at].1.get().is_some()) {
                key.1 = false;
            }
            let at = find(&known, &key).unwrap_or_else(|at| {
                known.insert(at, (key.clone(), Arc::default()));
                at
            });
            known[at].1.clone()
        };
        let mut mine = 0;
        // a second thread that wants the shape waits here for the first one
        cell.get_or_init(|| {
            let made = realize(geo, curves, measure);
            mine = made.bytes();
            made
        });
        if mine > 0 {
            let mut bytes = self.bytes.lock().unwrap();
            if *bytes + mine > CAP {
                self.known.lock().unwrap().retain(|e| e.0 != key);
            } else {
                *bytes += mine;
            }
        }
        cell
    }

    /// `make()`, or what it gave for an equal loft.
    pub(super) fn loft_crosses(&self, loft: &Value, make: impl FnOnce() -> Option<bool>) -> Option<bool> {
        let key = crate::realize::shape_key(1.0, loft, &[]);
        if let Some((_, known)) = self.lofts.lock().unwrap().iter().find(|e| e.0 == key) {
            return *known;
        }
        let out = make();
        self.lofts.lock().unwrap().push((key, out));
        out
    }

    /// Realize the shapes on all cores, so that [`Shapes::get`] finds them.
    pub(super) fn fill(&self, geos: &[(&Value, &[Curve])], measure: bool) {
        on_all_cores(geos.len(), |i| drop(self.get(geos[i].0, geos[i].1, measure)));
    }
}

fn realize(geo: &Value, curves: &[Curve], measure: bool) -> Made {
    crate::csg::take_admitted_crossing();
    crate::bevel::take_wide_cut();
    crate::bevel::take_narrow_cut();
    crate::bevel::take_missed();
    crate::realize::take_sweep_merge();
    let run = || crate::realize::realize_part(geo, curves);
    let made = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        if measure { crate::csg::measuring(run) } else { run() }
    }));
    let mut out = Made::default();
    if let Ok(Ok(Some(m))) = &made {
        out.chords = super::contact::chord_errors(m);
        out.wide_cut = crate::bevel::take_wide_cut();
        out.narrow_cut = crate::bevel::take_narrow_cut();
        out.missed = crate::bevel::take_missed();
        out.merged_sweep = crate::realize::take_sweep_merge();
        if measure {
            let left = m.is_kernel_output().then(|| crate::csg::crossing(m)).flatten();
            let admitted = crate::csg::take_admitted_crossing();
            out.crossing = [left, admitted].into_iter().flatten().max_by(|a, b| a.depth.total_cmp(&b.depth));
        }
    }
    let bare = |m: Mesh| {
        let tex = (m.tex, m.tex_maps.iter().map(|t| t.m).collect());
        Bare { pos: m.pos, tris: m.tris, prov: m.prov, copies: m.copies, tex }
    };
    out.mesh = made.ok().map(|r| r.map(|m| m.map(bare)));
    out
}

/// `items.map(job)`, on all cores.
pub(super) fn map_on_all_cores<T: Sync, R: Send>(items: &[T], job: impl Fn(&T) -> R + Sync) -> Vec<R> {
    map(items, !crate::timings::active(), job)
}

/// [`map_on_all_cores`], also under a recorder of the stage times. The caller has one span round
/// the call, and that span gets the time of all jobs.
pub(super) fn map_in_one_span<T: Sync, R: Send>(items: &[T], job: impl Fn(&T) -> R + Sync) -> Vec<R> {
    map(items, true, job)
}

fn map<T: Sync, R: Send>(items: &[T], wide: bool, job: impl Fn(&T) -> R + Sync) -> Vec<R> {
    if cfg!(target_arch = "wasm32") {
        return items.iter().map(job).collect();
    }
    let slots: Vec<Mutex<Option<R>>> = items.iter().map(|_| Mutex::new(None)).collect();
    spread(items.len(), wide, |i| {
        let made = job(&items[i]);
        *slots[i].lock().unwrap() = Some(made);
    });
    slots.into_iter().filter_map(|s| s.into_inner().unwrap()).collect()
}

/// Do `job(0)`, `job(1)`, … on all cores, and return when each one is done. In wasm, inside
/// another call of it, and under a recorder of the stage times, which sees one thread, the
/// jobs run here, one after the other. A panic of a job comes out of this call, the first job
/// first.
pub(super) fn on_all_cores(count: usize, job: impl Fn(usize) + Sync) {
    spread(count, !crate::timings::active(), job);
}

fn spread(count: usize, wide: bool, job: impl Fn(usize) + Sync) {
    #[cfg(target_arch = "wasm32")]
    let _ = wide;
    #[cfg(not(target_arch = "wasm32"))]
    {
        use std::sync::atomic::{AtomicUsize, Ordering};
        thread_local! {
            static INSIDE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
        }
        /// The evaluator descends once for each nested expression. The system gives the pages
        /// when they are used.
        const STACK: usize = 256 << 20;
        let cores = std::thread::available_parallelism().map_or(1, |n| n.get()).min(count);
        if cores > 1 && !INSIDE.get() && wide {
            let (next, mode) = (AtomicUsize::new(0), crate::fn_memo::mode());
            let panics = Mutex::new(Vec::new());
            let work = || {
                INSIDE.set(true);
                crate::eval::set_stack_budget(STACK - (STACK >> 2));
                crate::fn_memo::set_mode(mode);
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    if i >= count {
                        return;
                    }
                    if let Err(e) = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| job(i))) {
                        panics.lock().unwrap().push((i, e));
                    }
                }
            };
            std::thread::scope(|scope| {
                let start = || std::thread::Builder::new().stack_size(STACK).spawn_scoped(scope, work);
                // with no thread to have, this one does the work below
                (0..cores).filter(|_| start().is_ok()).count()
            });
            let mut panics = panics.into_inner().unwrap();
            panics.sort_by_key(|(i, _)| *i);
            if let Some((_, first)) = panics.into_iter().next() {
                std::panic::resume_unwind(first);
            }
            (next.load(Ordering::Relaxed)..count).for_each(job);
            return;
        }
    }
    (0..count).for_each(job);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[test]
    fn the_answers_come_in_the_order_of_the_items() {
        let items: Vec<usize> = (0..200).collect();
        let calls = AtomicUsize::new(0);
        let out = map_on_all_cores(&items, |i| {
            calls.fetch_add(1, Ordering::Relaxed);
            // a call inside a call runs on the thread that it is on
            map_on_all_cores(&[1, 2], |k| i * k).into_iter().sum::<usize>()
        });
        assert_eq!(out, items.iter().map(|i| 3 * i).collect::<Vec<_>>());
        assert_eq!(calls.into_inner(), 200);
    }

    #[test]
    fn the_panic_of_the_first_job_comes_out() {
        let out = std::panic::catch_unwind(|| {
            on_all_cores(50, |i| assert!(i % 20 != 7, "job {i}"));
        });
        let said = out.unwrap_err().downcast::<String>().unwrap();
        assert_eq!(*said, "job 7");
    }

    /// An equal shape is one realize, also from many threads, and a measured one serves both.
    #[test]
    fn an_equal_shape_is_realized_one_time() {
        let geo = |x: f64| {
            serde_json::json!({"$": "Prim", "kind": "box", "params": {"min": [0, 0, 0], "max": [x, 1, 1]}})
        };
        let (one, two) = (geo(1.0), geo(2.0));
        let shapes = Shapes::default();
        shapes.fill(&[&one, &two, &one, &one, &two].map(|g| (g, &[][..])), true);
        assert_eq!(shapes.known.lock().unwrap().len(), 2);
        let made = shapes.get(&geo(2.0), &[], false);
        assert!(Arc::ptr_eq(&made, &shapes.get(&two, &[], true)));
        let mesh = made.get().unwrap().mesh().unwrap().unwrap().unwrap();
        assert_eq!(mesh, crate::realize::realize_value(&two).unwrap().unwrap());
    }

    /// The review weighs and paints an array copy by copy, so the record of the copies stays.
    #[test]
    fn a_shared_shape_keeps_its_copies() {
        let cube = |x: f64| {
            serde_json::json!({"$": "Prim", "kind": "box", "params": {"min": [x, 0, 0], "max": [x + 0.5, 1, 1]}})
        };
        let geo = serde_json::json!({"$": "Group", "items": [cube(0.0), cube(1.0), cube(2.0)]});
        let mesh = Shapes::default().get(&geo, &[], true).get().unwrap().mesh().unwrap().unwrap().unwrap();
        assert_eq!(mesh.copies.len(), 3);
        assert!(mesh.copy_of_triangles().is_some());
    }
}
