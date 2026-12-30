//! The search trees of the parts, and what a rule measured on two of them, shared by the
//! reviews that belong together ([`Shapes`]).
//!
//! An option of a pick changes a few parts, and the review of it asks the same questions
//! about all the others. A [`Solid`] is one mesh in the frame that the rule reads. Two equal
//! meshes are one solid, bit for bit, so a measure of two solids is known by their numbers.

use std::sync::{Arc, OnceLock};

use super::{islands_of, shapes::CAP, solid_of, Island, Shapes};
use crate::realize::Mesh;

/// One mesh with its search tree.
pub(super) struct Solid {
    whole: Island,
    /// Its number in [`Shapes`]. `None` is a solid that did not fit.
    id: Option<usize>,
    pieces: OnceLock<Vec<Island>>,
}

impl std::ops::Deref for Solid {
    type Target = Island;
    fn deref(&self) -> &Island {
        &self.whole
    }
}

impl Solid {
    /// The contiguous chunks ([`islands_of`]).
    pub fn pieces(&self) -> &[Island] {
        self.pieces.get_or_init(|| islands_of(&self.whole))
    }

    fn is(&self, m: &Mesh) -> bool {
        let bits = |v: &crate::mat4::Vec3| v.map(f64::to_bits);
        let tri = |t: &[u32; 3]| t.map(|i| i as usize);
        self.verts.len() == m.pos.len()
            && self.tris.len() == m.tris.len()
            && self.verts.iter().zip(&m.pos).all(|(a, b)| bits(a) == bits(b))
            && self.tris.iter().zip(&m.tris).all(|(a, b)| *a == tri(b))
    }
}

/// What a rule measured.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Measure {
    /// The depth of `W-OVERLAP`.
    Overlap,
    /// The shared depth of `W-DETACH`.
    Joined,
}

pub(super) type Asked = (Measure, usize, usize, u64);

impl Shapes {
    pub(super) fn solid(&self, m: &Mesh) -> Arc<Solid> {
        let print = m.fingerprint();
        let find = |known: &[(u64, Arc<Solid>)]| {
            known.iter().find(|(p, s)| *p == print && s.is(m)).map(|(_, s)| s.clone())
        };
        if let Some(s) = find(&self.solids.lock().unwrap()) {
            return s;
        }
        let whole = solid_of(m);
        let mut known = self.solids.lock().unwrap();
        // another thread can be first
        if let Some(s) = find(&known) {
            return s;
        }
        // the vertices and the triangles, two times: the whole and the pieces
        let size = 48 * whole.verts.len() + 160 * whole.tris.len();
        let mut bytes = self.bytes.lock().unwrap();
        let fits = *bytes + size <= CAP;
        let s = Arc::new(Solid { whole, id: fits.then_some(known.len()), pieces: OnceLock::new() });
        if fits {
            *bytes += size;
            known.push((print, s.clone()));
        }
        s
    }

    /// `make()`, or the number that it gave for these two solids and this tolerance.
    pub(super) fn measured(&self, what: Measure, a: &Solid, b: &Solid, eps: f64, make: impl FnOnce() -> f64) -> f64 {
        let (Some(i), Some(k)) = (a.id, b.id) else { return make() };
        let key = (what, i, k, eps.to_bits());
        let at = |known: &[(Asked, f64)]| known.binary_search_by(|e| e.0.cmp(&key));
        {
            let known = self.asked.lock().unwrap();
            if let Ok(n) = at(&known) {
                return known[n].1;
            }
        }
        let out = make();
        let mut known = self.asked.lock().unwrap();
        if let Err(n) = at(&known) {
            known.insert(n, (key, out));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_solids_are_measured_one_time_for_each_tolerance() {
        let cube = |x: f64| {
            let geo = serde_json::json!({"$": "Prim", "kind": "box", "params": {"min": [x, 0, 0], "max": [1, 1, 1]}});
            crate::realize::realize_value(&geo).unwrap().unwrap()
        };
        let known = Shapes::default();
        let (a, b) = (known.solid(&cube(0.0)), known.solid(&cube(0.5)));
        assert!(Arc::ptr_eq(&a, &known.solid(&cube(0.0))));
        // the bits decide, so `-0.0` is another solid
        let mut other = cube(0.0);
        let zero = other.pos.iter_mut().flatten().find(|c| **c == 0.0).unwrap();
        *zero = -0.0;
        assert!(!Arc::ptr_eq(&a, &known.solid(&other)));
        let calls = std::cell::Cell::new(0);
        let ask = |what, a: &Solid, b: &Solid, eps| {
            known.measured(what, a, b, eps, || {
                calls.set(calls.get() + 1);
                f64::from(calls.get())
            })
        };
        assert_eq!(ask(Measure::Overlap, &a, &b, 0.1), 1.0);
        assert_eq!(ask(Measure::Overlap, &a, &b, 0.1), 1.0);
        assert_eq!(ask(Measure::Overlap, &b, &a, 0.1), 2.0);
        assert_eq!(ask(Measure::Overlap, &a, &b, 0.2), 3.0);
        assert_eq!(ask(Measure::Joined, &a, &b, 0.1), 4.0);
        assert_eq!(ask(Measure::Overlap, &a, &b, 0.1), 1.0);
    }
}
