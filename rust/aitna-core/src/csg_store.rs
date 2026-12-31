//! The cuts of the CSG kernel, and what they need, kept for the next boolean.
//!
//! A design cuts many parts with one body, and one drawer is the same as the next. The
//! preparation of an operand (the gates of [`crate::csg`] and the import) can cost more than
//! the cut. An operand is a function of the positions and the triangles of its mesh, and a
//! cut is a function of its two operands and the operation. So the store gives each SHAPE a
//! number, and it compares the positions and the triangles whole: a hit is what a new
//! calculation gives. No entry holds a provenance id or a texture map, so equal shapes at
//! two places of a design share. A smooth loft is here too: such a body often occurs in many
//! cuts, at many places.
//!
//! The store is one for each thread, so it lives across the steps of a slider, and [`CAP`]
//! bounds it: the entry of the oldest use goes first. A review does not read it, because it
//! measures each operand as it arrives.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use manifold_rust::types::OpType;

use crate::csg::{Cut, Operand};
use crate::geo::Piece;
use crate::mat4::Vec3;
use crate::realize::Mesh;

/// The most bytes that the store holds, by the estimates below. The memory of a wasm
/// instance never shrinks, so the limit holds at each insert.
const CAP: usize = 64 << 20;

/// About how many bytes one triangle takes in an operand: the half edges, the normals and
/// the search tree of the kernel.
const OPERAND_BYTES: usize = 240;
/// The same for the mesh of a shape or of a cut.
const MESH_BYTES: usize = 32;
/// The same for a loft, with its shading patches.
const LOFT_BYTES: usize = 176;

/// The number of a shape. No number comes two times.
type Shape = u64;
type CutKey = (Shape, Shape, OpType);

#[derive(Clone, PartialEq, Eq, Hash)]
enum Key {
    /// The fingerprint of the mesh, and whether the kernel made it: the gate lets the
    /// crossings of such a mesh through, and not those of another.
    Shape(u64, bool),
    Operand(Shape),
    Cut(Shape, Shape, u8),
    /// The bits of the inputs of a loft.
    Loft(Vec<u64>),
}

enum Value {
    Shape { pos: Vec<Vec3>, tris: Vec<[u32; 3]>, id: Shape },
    Operand(Rc<Operand>),
    Cut(Rc<Cut>),
    Loft(Rc<Mesh>),
}

struct Entry {
    value: Value,
    bytes: usize,
    /// The position of the last use in the order of all uses.
    tick: u64,
}

#[derive(Default)]
struct Store {
    entries: HashMap<Key, Entry>,
    bytes: usize,
    tick: u64,
}

thread_local! {
    static STORE: RefCell<Store> = RefCell::default();
}

impl Store {
    fn get(&mut self, key: &Key) -> Option<&Value> {
        self.tick += 1;
        let e = self.entries.get_mut(key)?;
        e.tick = self.tick;
        Some(&e.value)
    }

    fn put(&mut self, key: Key, value: Value, bytes: usize) {
        if bytes > CAP {
            return;
        }
        self.tick += 1;
        self.bytes += bytes;
        if let Some(old) = self.entries.insert(key, Entry { value, bytes, tick: self.tick }) {
            self.bytes -= old.bytes;
        }
        while self.bytes > CAP {
            let oldest = self.entries.iter().min_by_key(|(_, e)| e.tick).map(|(k, _)| k.clone());
            let Some(gone) = oldest.and_then(|k| self.entries.remove(&k)) else { return };
            self.bytes -= gone.bytes;
        }
    }
}

fn get<R>(key: &Key, read: impl FnOnce(&Value) -> Option<R>) -> Option<R> {
    STORE.with(|s| s.borrow_mut().get(key).and_then(read))
}

fn put(key: Key, value: Value, bytes: usize) {
    STORE.with(|s| s.borrow_mut().put(key, value, bytes));
}

/// The number of the shape of `m`: its positions and its triangles.
pub(crate) fn shape(m: &Mesh) -> Shape {
    let key = Key::Shape(m.fingerprint(), m.is_kernel_output());
    // the fingerprint reads the bits, so it tells `-0.0` from `0.0`
    let same = |v: &Value| match v {
        Value::Shape { pos, tris, id } if *pos == m.pos && *tris == m.tris => Some(*id),
        _ => None,
    };
    get(&key, same).unwrap_or_else(|| {
        let id = STORE.with(|s| s.borrow().tick);
        put(key, Value::Shape { pos: m.pos.clone(), tris: m.tris.clone(), id }, MESH_BYTES * m.tris.len());
        id
    })
}

pub(crate) fn operand(shape: Shape) -> Option<Rc<Operand>> {
    get(&Key::Operand(shape), |v| match v {
        Value::Operand(made) => Some(made.clone()),
        _ => None,
    })
}

pub(crate) fn keep_operand(shape: Shape, tris: usize, made: &Rc<Operand>) {
    put(Key::Operand(shape), Value::Operand(made.clone()), OPERAND_BYTES * tris);
}

pub(crate) fn cut((a, b, op): CutKey) -> Option<Rc<Cut>> {
    get(&Key::Cut(a, b, op as u8), |v| match v {
        Value::Cut(cut) => Some(cut.clone()),
        _ => None,
    })
}

pub(crate) fn keep_cut((a, b, op): CutKey, cut: &Rc<Cut>) {
    let tris = cut.made.as_ref().map_or(1, |(m, _)| m.tris.len());
    put(Key::Cut(a, b, op as u8), Value::Cut(cut.clone()), MESH_BYTES * tris);
}

/// The mesh of a loft in its own frame, from the store or from `make`.
pub(crate) fn loft(curves: &[Vec<Piece>], ruled: bool, capped: bool, make: impl FnOnce() -> Mesh) -> Mesh {
    let mut key = loft_key(curves, ruled, capped);
    key.extend(crate::detail::key());
    let key = Key::Loft(key);
    let kept = get(&key, |v| match v {
        Value::Loft(m) => Some(Mesh::clone(m)),
        _ => None,
    });
    kept.unwrap_or_else(|| {
        let made = make();
        put(key, Value::Loft(Rc::new(made.clone())), LOFT_BYTES * made.tris.len());
        made
    })
}

/// The bits of all that a loft is a function of. Each piece starts with the number of its
/// kind, and each curve with its length, so two keys are equal only for equal inputs.
fn loft_key(curves: &[Vec<Piece>], ruled: bool, capped: bool) -> Vec<u64> {
    let mut key = vec![u64::from(ruled) | u64::from(capped) << 1];
    for curve in curves {
        key.push(curve.len() as u64);
        for piece in curve {
            let (kind, points, numbers): (u64, &[[f64; 3]], &[f64]) = match piece {
                Piece::Line { a, b } => (0, &[*a, *b], &[]),
                Piece::Arc { center, radius, a0, a1, u, v } => (1, &[*center, *u, *v], &[*radius, *a0, *a1]),
                Piece::QuadBez { p0, p1, p2 } => (2, &[*p0, *p1, *p2], &[]),
                Piece::Cubic { c0, c1, c2, c3, end } => (3, &[*c0, *c1, *c2, *c3, *end], &[]),
            };
            key.push(kind);
            key.extend(points.iter().flatten().chain(numbers).map(|x| x.to_bits()));
        }
    }
    key
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_oldest_use_leaves_first_and_the_limit_holds() {
        let mut s = Store::default();
        let key = |i: u64| Key::Operand(i);
        let value = || Value::Loft(Rc::new(Mesh::new()));
        (0..4).for_each(|i| s.put(key(i), value(), CAP / 4));
        assert!(s.get(&key(0)).is_some());
        s.put(key(4), value(), CAP / 4);
        assert!(s.get(&key(1)).is_none(), "`0` was used after `1`");
        assert!(s.get(&key(0)).is_some() && s.bytes == CAP);
        // the same key counts one time, and a value over the limit does not stay
        s.put(key(4), value(), CAP / 8);
        assert_eq!(s.bytes, CAP / 8 * 7);
        s.put(key(5), value(), CAP + 1);
        assert!(s.get(&key(5)).is_none() && s.bytes == CAP / 8 * 7);
    }

    #[test]
    fn a_shape_is_its_positions_and_its_triangles() {
        let mesh = |x: f64| {
            let mut m = Mesh::new();
            m.pos = vec![[x, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
            m.tris = vec![[0, 1, 2]];
            m
        };
        let mut named = mesh(0.0);
        named.set_prov(vec![7]);
        assert_eq!(shape(&mesh(0.0)), shape(&named));
        assert_ne!(shape(&mesh(0.0)), shape(&mesh(-0.0)));
        assert_ne!(shape(&mesh(0.0)), shape(&mesh(f64::MIN_POSITIVE)));
        // the gate treats the kernel's own output in another way
        named.mark_kernel_output();
        assert_ne!(shape(&mesh(0.0)), shape(&named));
    }

    #[test]
    fn a_loft_is_known_by_each_bit_of_its_curves() {
        let line = |x: f64| vec![vec![Piece::Line { a: [0.0; 3], b: [x, 0.0, 0.0] }]];
        let made = std::cell::Cell::new(0);
        let get = |c: &[Vec<Piece>], ruled: bool| loft(c, ruled, true, || {
            made.set(made.get() + 1);
            Mesh::new()
        });
        for (x, ruled) in [(1.0, false), (1.0, false), (1.0, true), (0.0, false), (-0.0, false)] {
            get(&line(x), ruled);
        }
        assert_eq!(made.get(), 4);
    }
}
