//! The fast value of a texture expression over the many samples of one raster.
//!
//! [`texbake::sample_node_at`] is the definition. [`Shared::at`] gives the same bits, and it saves
//! three things that the samples of a raster repeat:
//!
//! - **A distinct part of the tree is found once for each sample.** A `let` that a design uses in
//!   three layers is three equal subtrees, and a worn hull of `strike_craft` had 36 leaves of which
//!   19 were different.
//! - **A frame is read once for each sample**, however many leaves have it.
//! - **A noise keeps the lattice cell of the sample before.** The samples of a texel, and of its
//!   neighbours, are mostly in one cell, and the eight gradients of a cell cost more than the rest.
//!
//! A thread keeps what it found last, so the raster can use each core and the order of the samples
//! changes only the time.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use crate::texbake::{
    fade, lerp, mix_key, node_at, on_flat_face, sample3_with, sample_phased, Below, Local,
    LocalPoint, Sample, TexNode, TexSpec, FBM3_GAIN, GX, GY, GZ, HASH_P,
};

/// A texture expression, ready for many samples.
pub struct Shared<'a> {
    /// The distinct nodes, children first, so the root is the last one.
    nodes: Vec<Node<'a>>,
    /// The distinct frames of the leaves.
    frames: Vec<Local>,
    /// The leaves that are a `noise`.
    noises: usize,
    /// The number of values that more than one node reads.
    kept: usize,
    /// The name of this expression in [`SCRATCH`]. No other one ever has it.
    id: u64,
}

struct Node<'a> {
    node: &'a TexNode,
    below: [usize; 3],
    /// Its place in the values that one sample keeps, when more than one node reads it.
    keep: Option<usize>,
    /// The places of a leaf in the frames and in the noises. A noise that a `phase` moves has them too.
    frame: usize,
    noise: usize,
}

/// What one thread keeps between the samples of one expression.
struct Scratch {
    id: u64,
    /// The number of the sample. A value with another number is from an older one.
    now: u64,
    kept: Vec<(u64, [f64; 3])>,
    frames: Vec<(u64, LocalPoint)>,
    noises: Vec<[Cell; 4]>,
}

/// The expressions that one thread keeps: a raster has at most three.
const EXPRESSIONS: usize = 4;

thread_local! {
    static SCRATCH: RefCell<Vec<Scratch>> = const { RefCell::new(Vec::new()) };
}

/// `f64::floor`, but a cell at 0 can have the other sign of zero. The noise does not change: a zero
/// only goes into sums and products, and the last step adds ½.
///
/// x86-64 has no instruction for `floor` in its base set, so there it is a call into the C library.
#[inline(always)]
fn floor(x: f64) -> f64 {
    // above 2^52 there is no fraction, and a NaN fails the comparison
    if cfg!(not(target_arch = "wasm32")) && x.abs() < 4_503_599_627_370_496.0 {
        let whole = x as i64 as f64;
        return if whole > x { whole - 1.0 } else { whole };
    }
    x.floor()
}

/// The gradients at the eight corners of one lattice cell of a `noise`.
#[derive(Clone, Copy)]
struct Cell {
    at: [f64; 3],
    gradients: [[f64; 3]; 8],
}

impl Cell {
    /// NaN is equal to no cell, so the first sample fills it.
    const EMPTY: Cell = Cell {
        at: [f64::NAN; 3],
        gradients: [[0.0; 3]; 8],
    };

    #[inline(never)]
    fn fill(&mut self, at: [f64; 3]) {
        let two = |k: usize| {
            let h = (at[k] as i64 as u32).wrapping_mul(HASH_P[k]);
            [h, h.wrapping_add(HASH_P[k])]
        };
        let (x, y, z) = (two(0), two(1), two(2));
        for (i, g) in self.gradients.iter_mut().enumerate() {
            let k = (mix_key(x[i & 1] ^ y[i >> 1 & 1] ^ z[i >> 2]) % 12) as usize;
            *g = [GX[k], GY[k], GZ[k]];
        }
        self.at = at;
    }

    /// The bits of `texbake::perlin3`.
    #[inline(always)]
    fn perlin(&mut self, x: f64, y: f64, z: f64) -> f64 {
        let at = [floor(x), floor(y), floor(z)];
        if self.at != at {
            self.fill(at);
        }
        let (fx, fy, fz) = (x - at[0], y - at[1], z - at[2]);
        let (gx, gy, gz) = (fx - 1.0, fy - 1.0, fz - 1.0);
        let g = |i: usize, dx: f64, dy: f64, dz: f64| {
            let g = self.gradients[i];
            g[0] * dx + g[1] * dy + g[2] * dz
        };
        let (u, v, w) = (fade(fx), fade(fy), fade(fz));
        let x00 = lerp(g(0, fx, fy, fz), g(1, gx, fy, fz), u);
        let x10 = lerp(g(2, fx, gy, fz), g(3, gx, gy, fz), u);
        let x01 = lerp(g(4, fx, fy, gz), g(5, gx, fy, gz), u);
        let x11 = lerp(g(6, fx, gy, gz), g(7, gx, gy, gz), u);
        lerp(lerp(x00, x10, v), lerp(x01, x11, v), w)
    }
}

/// The bits of `texbake::fbm3`, with one cell for each octave.
#[inline]
fn fbm3(cells: &mut [Cell; 4], x: f64, y: f64, z: f64) -> f64 {
    let (mut s, mut amp, mut norm, mut f) = (0.0, 1.0, 0.0, 1.0);
    for cell in cells {
        s += amp * cell.perlin(x * f, y * f, z * f);
        norm += amp;
        amp *= 0.5;
        f *= 2.0;
    }
    (0.5 + FBM3_GAIN * (s / norm)).clamp(0.0, 1.0)
}

/// Collects the distinct nodes of a tree.
#[derive(Default)]
struct Builder<'a> {
    seen: HashMap<String, usize>,
    nodes: Vec<Node<'a>>,
    frames: Vec<Local>,
    noises: usize,
    readers: Vec<usize>,
}

impl<'a> Builder<'a> {
    fn add(&mut self, n: &'a TexNode) -> usize {
        let mut below = [usize::MAX; 3];
        for (slot, c) in below.iter_mut().zip(n.children()) {
            *slot = self.add(c);
        }
        // The text of an `f64` in Rust reads back to the same bits.
        let key = match n {
            TexNode::Const(c) => format!("c{c:?}"),
            TexNode::Leaf(spec) => format!("l{spec:?}"),
            TexNode::Image(grid, f) => format!("i{:p}{f:?}", Arc::as_ptr(grid)),
            TexNode::Phase(..) => format!("p{below:?}"),
            TexNode::Mix(..) => format!("m{below:?}"),
            TexNode::Mul(..) => format!("*{below:?}"),
            TexNode::Add(..) => format!("+{below:?}"),
            TexNode::Sub(..) => format!("-{below:?}"),
            TexNode::Smoothstep(_, lo, hi) => format!("s{below:?}{lo:?},{hi:?}"),
            TexNode::Clamp(_, lo, hi) => format!("k{below:?}{lo:?},{hi:?}"),
            TexNode::Remap(_, lo, hi) => format!("r{below:?}{lo:?},{hi:?}"),
        };
        if let Some(&i) = self.seen.get(&key) {
            return i;
        }
        for &c in below.iter().filter(|&&c| c != usize::MAX) {
            self.readers[c] += 1;
        }
        let (mut frame, mut noise) = (0, 0);
        match n {
            TexNode::Leaf(spec) => {
                let local = Local::of(spec);
                let known = self.frames.iter().position(|f| *f == local);
                frame = known.unwrap_or(self.frames.len());
                if known.is_none() {
                    self.frames.push(local);
                }
                noise = self.noises;
                self.noises += usize::from(spec.kind == crate::texbake::Kind::Noise);
            }
            TexNode::Phase(..) => {
                (frame, noise) = (self.nodes[below[0]].frame, self.nodes[below[0]].noise);
            }
            _ => {}
        }
        self.nodes.push(Node {
            node: n,
            below,
            keep: None,
            frame,
            noise,
        });
        self.readers.push(0);
        self.seen.insert(key, self.nodes.len() - 1);
        self.nodes.len() - 1
    }
}

impl<'a> Shared<'a> {
    pub fn new(root: &'a TexNode) -> Shared<'a> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let mut b = Builder::default();
        b.add(root);
        let mut kept = 0;
        for (n, readers) in b.nodes.iter_mut().zip(&b.readers) {
            if *readers > 1 && !matches!(n.node, TexNode::Const(_)) {
                n.keep = Some(kept);
                kept += 1;
            }
        }
        Shared {
            nodes: b.nodes,
            frames: b.frames,
            noises: b.noises,
            kept,
            id: NEXT.fetch_add(1, Ordering::Relaxed),
        }
    }

    /// [`texbake::sample_node_at`](crate::texbake::sample_node_at) of the whole expression.
    pub fn at(&self, s: &Sample) -> [f64; 3] {
        SCRATCH.with(|all| {
            let all = &mut *all.borrow_mut();
            let i = all.iter().position(|x| x.id == self.id);
            let i = i.unwrap_or_else(|| self.enter(all));
            let scratch = &mut all[i];
            scratch.now += 1;
            self.value(self.nodes.len() - 1, s, scratch)
        })
    }

    /// Make room for this expression, in the place of the oldest one.
    #[cold]
    fn enter(&self, all: &mut Vec<Scratch>) -> usize {
        if all.len() == EXPRESSIONS {
            all.remove(0);
        }
        all.push(Scratch {
            id: self.id,
            now: 0,
            kept: vec![(0, [0.0; 3]); self.kept],
            frames: vec![(0, LocalPoint([0.0; 3])); self.frames.len()],
            noises: vec![[Cell::EMPTY; 4]; self.noises],
        });
        all.len() - 1
    }

    fn value(&self, i: usize, s: &Sample, scratch: &mut Scratch) -> [f64; 3] {
        let n = &self.nodes[i];
        if let Some(k) = n.keep {
            let (found, v) = scratch.kept[k];
            if found == scratch.now {
                return v;
            }
        }
        let v = node_at(n.node, s, &mut At(self, n, s, scratch));
        if let Some(k) = n.keep {
            scratch.kept[k] = (scratch.now, v);
        }
        v
    }
}

/// One node of an expression at one sample.
struct At<'a, 'b>(&'a Shared<'b>, &'a Node<'b>, &'a Sample, &'a mut Scratch);

impl Below for At<'_, '_> {
    fn child(&mut self, k: usize) -> [f64; 3] {
        self.0.value(self.1.below[k], self.2, self.3)
    }

    fn leaf(&mut self, spec: &TexSpec, phase: f64) -> [f64; 3] {
        let At(shared, node, s, scratch) = self;
        match &s.solid {
            Some(at) if !at.mark || spec.frame.is_some() => {
                let (found, local) = &mut scratch.frames[node.frame];
                if *found != scratch.now {
                    *found = scratch.now;
                    *local = shared.frames[node.frame].at(at.p, at.lo, at.span);
                }
                let q = on_flat_face(spec, local.scaled(spec), at.n);
                let cells = &mut scratch.noises;
                sample3_with(spec, q, phase, |x, y, z| fbm3(&mut cells[node.noise], x, y, z))
            }
            _ => sample_phased(spec, s.puv[0], s.puv[1], phase),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::texbake::{sample_node_at, spec_from_def, SolidAt};
    use serde_json::json;

    fn leaf(kind: &str, key: &str, size: f64, more: serde_json::Value) -> TexNode {
        let mut def = json!({"$": "TextureDef", "pattern": kind, key: size});
        for (k, v) in more.as_object().into_iter().flatten() {
            def[k] = v.clone();
        }
        TexNode::Leaf(spec_from_def(&def, false).unwrap())
    }
    #[test]
    fn a_shared_expression_gives_the_same_bits() {
        let leaf = |kind: &str, scale: f64| super::tests::leaf(kind, "scale", scale, json!({}));
        let b = Box::new;
        let mask = || {
            let sum = TexNode::Add(
                b(leaf("noise", 5.0)),
                b(TexNode::Mul(
                    b(TexNode::Const([0.6; 3])),
                    b(leaf("noise", 0.8)),
                )),
            );
            TexNode::Smoothstep(b(sum), 0.8, 0.9)
        };
        let worn = TexNode::Mix(
            b(leaf("dots", 7.0)),
            b(TexNode::Phase(b(leaf("wave", 3.0)), b(mask()))),
            b(mask()),
        );
        let tree = TexNode::Sub(
            b(TexNode::Mix(
                b(worn.clone()),
                b(TexNode::Remap(b(worn), 0.2, 0.7)),
                b(mask()),
            )),
            b(TexNode::Mul(
                b(TexNode::Clamp(b(mask()), 0.0, 0.5)),
                b(leaf("checker", 4.0)),
            )),
        );
        let shared = Shared::new(&tree);
        assert!(
            shared.kept > 0,
            "nothing is shared"
        );
        let (mut zero, mut part) = (0, 0);
        for i in 0..4000 {
            let k = f64::from(i);
            let p = [
                k * 0.754_877 % 1.0,
                k * 0.569_840 % 1.0,
                k * 0.618_034 % 1.0,
            ];
            let solid = (i % 2 == 0).then_some(SolidAt {
                p,
                lo: [0.0; 3],
                span: [1.0; 3],
                n: [0.0, 0.0, 1.0],
                mark: false,
            });
            let s = Sample {
                uv: [p[0], p[1]],
                puv: [p[0], p[1]],
                solid,
            };
            assert_eq!(
                shared.at(&s).map(f64::to_bits),
                sample_node_at(&tree, &s).map(f64::to_bits)
            );
            // the value of a mix where its mask is 0, and where it is not
            let m = sample_node_at(&mask(), &s)[0];
            if m == 0.0 {
                zero += 1
            } else {
                part += 1
            }
        }
        assert!(zero > 100 && part > 100, "{zero} and {part}");
    }

    #[test]
    fn the_noise_of_a_cell_is_the_noise() {
        let slow = |x, y, z| {
            let TexNode::Leaf(spec) = leaf("noise", "pitch", 1.0, json!({})) else {
                unreachable!()
            };
            sample3_with(&spec, [x, y, z], 0.0, crate::texbake::fbm3)[0]
        };
        let fast = |cells: &mut [Cell; 4], x, y, z| {
            let c = crate::texbake::LATTICE_OFFSET;
            fbm3(cells, x + c, y + c, z + c)
        };
        let mut cells = [Cell::EMPTY; 4];
        let hard = [
            -0.5, -0.0, 0.0, 0.5, 1.5, -1e-300, 0.499_999_999_999_999_94, -7.25, 1e9 + 0.3, -1e15, 4.6e15, -9e18, 3e40,
        ];
        for x in hard {
            for y in hard {
                for z in hard {
                    let (a, b) = (slow(x, y, z), fast(&mut cells, x, y, z));
                    assert!(a.to_bits() == b.to_bits(), "{x} {y} {z}: {a} {b}");
                }
            }
        }
        // a walk, so most samples find their cell again
        for i in 0..200_000 {
            let k = f64::from(i) * 0.000_31 - 30.0;
            let (x, y, z) = (k, 0.37 * k - 2.0, 5.0 - 1.7 * k);
            assert_eq!(slow(x, y, z).to_bits(), fast(&mut cells, x, y, z).to_bits(), "{i}");
        }
    }

    /// Leaves with one frame and different scales, a frame of its own, a stretch, and the box of the
    /// part. The samples walk along lines, so a cell is found again, and they jump between parts.
    #[test]
    fn a_kept_cell_and_a_kept_frame_give_the_same_bits() {
        let turned = json!([[0.1, -0.2, 0.3], [0.6, 0.0, 0.8], [0.8, 0.0, -0.6]]);
        let mut leaves = Vec::new();
        for kind in ["noise", "wave", "rings", "voronoi", "checker", "gradient"] {
            for (key, size) in [("pitch", 0.11), ("pitch", 0.013), ("scale", 3.0)] {
                leaves.push(leaf(kind, key, size, json!({})));
                leaves.push(leaf(kind, key, size, json!({"stretch": 22.0})));
                leaves.push(leaf(kind, key, size, json!({"frame": turned, "stretch": 5.0})));
            }
        }
        let sum = |l: &[TexNode]| {
            let add = |a: TexNode, b: TexNode| TexNode::Add(Box::new(a), Box::new(b));
            l.iter().cloned().reduce(add).unwrap()
        };
        let phase = TexNode::Phase(Box::new(leaves[2].clone()), Box::new(leaves[0].clone()));
        let trees = [
            sum(&leaves),
            TexNode::Mul(Box::new(sum(&leaves[..9])), Box::new(phase)),
            leaves[1].clone(),
            leaves[4].clone(),
            leaves[8].clone(),
        ];
        // more expressions than a thread keeps, one after the other for each sample
        let fast: Vec<Shared> = trees.iter().map(Shared::new).collect();
        assert!(fast.len() > EXPRESSIONS && fast[0].frames.len() == 6);
        for i in 0..3000 {
            let k = f64::from(i % 1000) * 0.0011;
            let part = f64::from(i / 7 % 2);
            let s = Sample {
                uv: [k, 0.3],
                puv: [0.7, k],
                solid: Some(SolidAt {
                    p: [k - 0.5, 0.4 * k - 0.1, part - 0.2 * k],
                    lo: [-0.5, -0.1, part - 1.0],
                    span: [1.0, 0.0, 2.0 + part],
                    n: [0.0, 0.0, 1.0],
                    mark: i % 5 == 0,
                }),
            };
            for (tree, fast) in trees.iter().zip(&fast) {
                let bits = |c: [f64; 3]| c.map(f64::to_bits);
                assert_eq!(bits(fast.at(&s)), bits(sample_node_at(tree, &s)), "{i}");
            }
        }
    }
}
