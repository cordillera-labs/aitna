//! The MESH CACHE of the build session: the realized mesh of a SHAPE, kept from one
//! edit to the next and shared by the parts of one asset (live-edit plan, step 3).
//!
//! `aitna_core::realize::realize_part_in` splits a part into its shape and its place,
//! and asks this store for the mesh of the shape. The key holds all that the mesh is a
//! function of: the shape's `geo`, its uniform scale and its exact curves. A hit
//! compares the whole key, so a hit is the mesh that a new realize gives. No
//! invalidation exists and none is necessary: a change of the source that reaches the
//! mesh changes the key. The place is not in the key, so a part that only moves is a
//! hit, and equal parts of one asset are one entry (DECISIONS, "The mesh cache keys a
//! shape by its whole payload").
//!
//! The SHADING NORMALS of a part have an entry of their own. They are a function of the
//! placed mesh, so their key is the whole payload of the part.
//!
//! The store is one for each thread, because a [`super::BuildSession`] lives for one
//! edit only. Two limits bound it: an entry leaves when the last [`KEEP_BUILDS`]
//! builds did not use it, and the store holds at most [`CAP_BYTES`]. An entry larger
//! than the cap is not stored.
//!
//! The one-call entries (`realize_glb` and its kin), the CLI and the review do not
//! read the cache. The review must not: it measures each boolean as it runs.

use std::cell::RefCell;
use std::collections::HashMap;

use aitna_core::geo::Curve;
use aitna_core::realize::{realize_part_in, shape_key, Mesh, Realized};

use super::Shaded;

/// An entry stays while one of this many last builds used it. Two is the value that
/// serves an edit and its undo.
const KEEP_BUILDS: u64 = 2;

/// The most bytes that the store holds. The memory of a wasm instance never shrinks,
/// so the limit holds at each insert and not only after a build.
const CAP_BYTES: usize = 128 << 20;

type Normals = Vec<[[f64; 3]; 3]>;

/// What an entry holds. The keys of the two kinds differ in their first byte.
#[derive(Clone, Debug, PartialEq)]
enum Kept {
    Shape(Box<Realized>),
    Normals(Normals),
}

struct Entry {
    value: Kept,
    bytes: usize,
    /// The build that used the entry last.
    build: u64,
    /// The position of the last use in the order of all uses.
    tick: u64,
}

struct Store {
    entries: HashMap<Vec<u8>, Entry>,
    bytes: usize,
    cap: usize,
    build: u64,
    tick: u64,
}

impl Store {
    fn new(cap: usize) -> Store {
        Store {
            entries: HashMap::new(),
            bytes: 0,
            cap,
            build: 0,
            tick: 0,
        }
    }

    fn get(&mut self, key: &[u8]) -> Option<Kept> {
        self.tick += 1;
        let e = self.entries.get_mut(key)?;
        (e.build, e.tick) = (self.build, self.tick);
        Some(e.value.clone())
    }

    fn put(&mut self, key: Vec<u8>, value: &Kept) {
        let bytes = key.len() + size_of(value);
        if bytes > self.cap {
            return;
        }
        while self.bytes + bytes > self.cap {
            let Some(oldest) = self
                .entries
                .iter()
                .min_by_key(|(_, e)| e.tick)
                .map(|(k, _)| k.clone())
            else {
                break;
            };
            self.remove(&oldest);
        }
        self.tick += 1;
        let entry = Entry {
            value: value.clone(),
            bytes,
            build: self.build,
            tick: self.tick,
        };
        self.bytes += bytes;
        if let Some(old) = self.entries.insert(key, entry) {
            self.bytes -= old.bytes;
        }
    }

    fn remove(&mut self, key: &[u8]) {
        if let Some(e) = self.entries.remove(key) {
            self.bytes -= e.bytes;
        }
    }

    /// Start a build, and drop each entry that the last [`KEEP_BUILDS`] did not use.
    fn begin(&mut self) {
        self.build += 1;
        let oldest = self.build.saturating_sub(KEEP_BUILDS);
        self.entries.retain(|_, e| e.build >= oldest);
        self.bytes = self.entries.values().map(|e| e.bytes).sum();
    }
}

thread_local! {
    static STORE: RefCell<Store> = RefCell::new(Store::new(CAP_BYTES));
}

/// Start one build of a session.
pub(super) fn begin_build() {
    STORE.with(|s| s.borrow_mut().begin());
}

/// [`super::realize_shaded`], through the cache. A panic of the realizer passes through and
/// leaves no entry.
pub(super) fn realize_part_cached(
    geo: &serde_json::Value,
    curves: &[Curve],
) -> Result<Option<Shaded>, String> {
    let placed = realize_part_in(geo, curves, &mut |key, make| {
        let key = key();
        let hit = STORE.with(|s| s.borrow_mut().get(&key));
        aitna_core::timings::note_mesh_cache(hit.is_some());
        if let Some(Kept::Shape(value)) = hit {
            return *value;
        }
        let value = make();
        STORE.with(|s| {
            s.borrow_mut()
                .put(key, &Kept::Shape(Box::new(value.clone())))
        });
        value
    })?;
    Ok(placed.map(|p| {
        let key = normals_key(geo, curves);
        if let Some(Kept::Normals(n)) = STORE.with(|s| s.borrow_mut().get(&key)) {
            return (p, n);
        }
        let n = aitna_core::shade::corner_normals(&p.mesh);
        STORE.with(|s| s.borrow_mut().put(key, &Kept::Normals(n.clone())));
        (p, n)
    }))
}

/// The key of the normals of a part: the word that no key of a shape starts with, and the
/// whole payload.
fn normals_key(geo: &serde_json::Value, curves: &[Curve]) -> Vec<u8> {
    let mut key = b"normals\n".to_vec();
    key.extend_from_slice(&shape_key(1.0, geo, curves));
    key
}

fn heap<T>(v: &Vec<T>) -> usize {
    v.capacity() * std::mem::size_of::<T>()
}

/// The heap bytes of an entry.
fn size_of(value: &Kept) -> usize {
    let mesh = |m: &Mesh| {
        heap(&m.pos)
            + heap(&m.tris)
            + heap(&m.prov)
            + heap(&m.tex)
            + heap(&m.tex_maps)
            + heap(&m.ways)
            + heap(&m.field.patches)
            + heap(&m.field.rims)
            + heap(&m.quads)
            + heap(&m.copies)
    };
    match value {
        Kept::Shape(made) => match made.as_ref() {
            Ok(m) => m.as_ref().map_or(0, mesh),
            Err(msg) => msg.len(),
        },
        Kept::Normals(n) => heap(n),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cube(m: f64) -> Kept {
        let mut mesh = Mesh::default();
        mesh.pos = vec![[m; 3]; 100];
        Kept::Shape(Box::new(Ok(Some(mesh))))
    }

    #[test]
    fn the_cap_drops_the_oldest_use_first() {
        let one = 1 + size_of(&cube(0.0));
        let mut s = Store::new(2 * one);
        s.put(b"a".to_vec(), &cube(1.0));
        s.put(b"b".to_vec(), &cube(2.0));
        assert_eq!(s.get(b"a"), Some(cube(1.0)));
        s.put(b"c".to_vec(), &cube(3.0));
        assert!(s.get(b"b").is_none(), "`a` was used after `b`");
        assert!(s.get(b"a").is_some() && s.get(b"c").is_some());
        assert_eq!(s.bytes, 2 * one);
        // the same key again counts once
        s.put(b"c".to_vec(), &cube(4.0));
        assert_eq!(s.bytes, one * s.entries.len());
    }

    /// An entry larger than the cap is not stored, and it drops nothing.
    #[test]
    fn an_entry_over_the_cap_is_not_stored() {
        let mut s = Store::new(1000);
        let no = Kept::Shape(Box::new(Err("no".into())));
        s.put(b"small".to_vec(), &no);
        s.put(b"big".to_vec(), &cube(1.0));
        assert!(s.get(b"big").is_none());
        assert_eq!(s.get(b"small"), Some(no));
    }

    #[test]
    fn an_entry_stays_for_two_builds() {
        let mut s = Store::new(CAP_BYTES);
        s.begin();
        s.put(b"a".to_vec(), &cube(1.0));
        s.begin();
        s.begin();
        assert!(s.get(b"a").is_some(), "one build did not use it");
        for _ in 0..3 {
            s.begin();
        }
        assert!(s.get(b"a").is_none(), "two builds did not use it");
        assert_eq!(s.bytes, 0);
    }
}
