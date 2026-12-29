//! The MESH CACHE of the build session: the realized mesh of a part with its shading
//! normals, kept from one edit to the next (live-edit plan, step 3).
//!
//! `aitna_core::realize::realize_part` is a function of two values, the part's `geo`
//! and its exact `curves`. The key holds the whole of both, and a hit compares the
//! whole key, so a hit is the mesh that a new realize gives. No invalidation exists
//! and none is necessary: a change of the source that reaches the mesh changes the
//! key.
//!
//! The key holds the outer placement of the part too. The realizer moves the
//! operands of a boolean BEFORE it cuts them, so the same shape at another placement
//! can get other triangles. Two equal parts of one asset at two placements are thus
//! two entries (DECISIONS, "The mesh cache keys a part by its whole payload").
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

use super::{realize_shaded, Shaded};

/// An entry stays while one of this many last builds used it. Two is the value that
/// serves an edit and its undo.
const KEEP_BUILDS: u64 = 2;

/// The most bytes that the store holds. The memory of a wasm instance never shrinks,
/// so the limit holds at each insert and not only after a build.
const CAP_BYTES: usize = 128 << 20;

type Realized = Result<Option<Shaded>, String>;

struct Entry {
    value: Realized,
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

    fn get(&mut self, key: &[u8]) -> Option<Realized> {
        self.tick += 1;
        let e = self.entries.get_mut(key)?;
        (e.build, e.tick) = (self.build, self.tick);
        Some(e.value.clone())
    }

    fn put(&mut self, key: Vec<u8>, value: &Realized) {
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

/// [`realize_shaded`], through the cache. A panic of the realizer passes through and
/// leaves no entry.
pub(super) fn realize_part_cached(geo: &serde_json::Value, curves: &[Curve]) -> Realized {
    let key = key_of(geo, curves);
    let hit = STORE.with(|s| s.borrow_mut().get(&key));
    aitna_core::timings::note_mesh_cache(hit.is_some());
    if let Some(value) = hit {
        return value;
    }
    let value = realize_shaded(geo, curves);
    STORE.with(|s| s.borrow_mut().put(key, &value));
    value
}

/// The two inputs as text. `serde_json` and `Debug` both write the shortest decimal
/// that reads back as the same `f64`, and both keep the sign of a zero, so two keys
/// are equal only for equal inputs. `Value` has an `Eq` of its own, which calls 0.0
/// and -0.0 equal and so cannot serve.
fn key_of(geo: &serde_json::Value, curves: &[Curve]) -> Vec<u8> {
    let mut key = geo.to_string().into_bytes();
    if !curves.is_empty() {
        // JSON text holds no raw newline
        key.extend_from_slice(format!("\n{curves:?}").as_bytes());
    }
    key
}

/// The heap bytes of a result.
fn size_of(value: &Realized) -> usize {
    fn heap<T>(v: &Vec<T>) -> usize {
        v.capacity() * std::mem::size_of::<T>()
    }
    match value {
        Ok(Some((m, normals))) => {
            heap(normals)
                + heap(&m.pos)
                + heap(&m.tris)
                + heap(&m.prov)
                + heap(&m.tex)
                + heap(&m.tex_maps)
                + heap(&m.field.patches)
                + heap(&m.field.rims)
                + heap(&m.quads)
                + heap(&m.copies)
        }
        Ok(None) => 0,
        Err(msg) => msg.len(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use aitna_core::realize::Mesh;
    use serde_json::json;

    fn cube(m: f64) -> Realized {
        let mut mesh = Mesh::default();
        mesh.pos = vec![[m; 3]; 100];
        Ok(Some((mesh, Vec::new())))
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
        s.put(b"small".to_vec(), &Err("no".into()));
        s.put(b"big".to_vec(), &cube(1.0));
        assert!(s.get(b"big").is_none());
        assert_eq!(s.get(b"small"), Some(Err("no".into())));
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

    /// Each input reaches the key: the sign of a zero, the last bit of a number,
    /// and the exact curves.
    #[test]
    fn the_key_holds_each_bit_of_both_inputs() {
        let at = |x: f64| key_of(&json!({ "m": [x] }), &[]);
        assert_ne!(at(0.0), at(-0.0));
        assert_ne!(at(0.1), at(f64::from_bits(0.1f64.to_bits() + 1)));
        let curve = |x: f64| Curve {
            pts: vec![[0.0; 3]],
            pieces: vec![aitna_core::geo::Piece::Line {
                a: [0.0; 3],
                b: [x, 0.0, 0.0],
            }],
        };
        let with = |c: &[Curve]| key_of(&json!({}), c);
        assert_ne!(with(&[]), with(&[curve(1.0)]));
        assert_ne!(with(&[curve(0.0)]), with(&[curve(-0.0)]));
        assert_ne!(with(&[curve(1.0)]), with(&[curve(1.0), curve(1.0)]));
    }
}
