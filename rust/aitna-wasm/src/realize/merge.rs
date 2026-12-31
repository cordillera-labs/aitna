//! One vertex for equal corners (DECISIONS, "Equal corners of a textured part are one
//! vertex").
//!
//! A textured part has a value of each attribute at each CORNER of each triangle, because
//! a UV can differ on the two sides of an edge. Most corners at one point do not differ.
//! Two corners are one vertex when EVERY attribute has the same bits, so the corner stream
//! that a reader gets through the indices does not change by a bit.

use super::pack::PackedPart;
use std::borrow::Cow;

/// The vertices of a corner stream.
pub(super) struct Merge {
    /// The vertex of each corner.
    pub of: Vec<u32>,
    /// The first corner of each vertex, in the order of first use.
    pub first: Vec<u32>,
}

/// One attribute: `N` numbers for each corner.
pub(super) trait Stream {
    fn hash(&self, corner: usize, seed: u64) -> u64;
    fn same(&self, a: usize, b: usize) -> bool;
}

impl<const N: usize> Stream for Vec<[f32; N]> {
    fn hash(&self, corner: usize, seed: u64) -> u64 {
        self[corner].iter().fold(seed, |h, x| {
            (h.rotate_left(5) ^ u64::from(x.to_bits())).wrapping_mul(0x517c_c1b7_2722_0a95)
        })
    }

    fn same(&self, a: usize, b: usize) -> bool {
        self[a].map(f32::to_bits) == self[b].map(f32::to_bits)
    }
}

/// The value at each vertex: of `corners` through `merge`, or `corners` itself.
pub(super) fn at_vertices<'a, const N: usize>(
    merge: Option<&Merge>,
    corners: &'a [[f32; N]],
) -> Cow<'a, [[f32; N]]> {
    merge.map_or(Cow::Borrowed(corners), |m| Cow::Owned(m.pick(corners)))
}

impl Merge {
    /// The vertices of a textured part, whose vertices are its corners.
    pub fn of_part(p: &PackedPart) -> Merge {
        let mut streams: Vec<&dyn Stream> = vec![&p.pos, &p.normals];
        streams.extend(p.uvs.iter().map(|u| u as &dyn Stream));
        streams.extend(p.tangents.iter().map(|t| t as &dyn Stream));
        // two corners that are equal at rest can part when the shape changes
        streams.extend(p.targets.iter().flatten().map(|t| t as &dyn Stream));
        Merge::new(p.pos.len(), &streams)
    }

    /// Merge the `n` corners whose values are equal in each of `streams`.
    pub fn new(n: usize, streams: &[&dyn Stream]) -> Merge {
        const EMPTY: u32 = u32::MAX;
        // open addressing, at most half full
        let mask = (2 * n).next_power_of_two().max(2) - 1;
        let mut table = vec![EMPTY; mask + 1];
        let mut out = Merge {
            of: Vec::with_capacity(n),
            first: Vec::new(),
        };
        for c in 0..n {
            let h = streams.iter().fold(0, |h, s| s.hash(c, h));
            // the high bits of a product are the mixed ones
            let mut at = (h >> 32) as usize & mask;
            let vertex = loop {
                match table[at] {
                    EMPTY => {
                        let v = out.first.len() as u32;
                        table[at] = v;
                        out.first.push(c as u32);
                        break v;
                    }
                    v => {
                        let old = out.first[v as usize] as usize;
                        if streams.iter().all(|s| s.same(old, c)) {
                            break v;
                        }
                    }
                }
                at = (at + 1) & mask;
            };
            out.of.push(vertex);
        }
        out
    }

    /// Has `stream` one value at each vertex?
    pub fn fits(&self, stream: &dyn Stream) -> bool {
        (0..self.of.len()).all(|c| stream.same(c, self.first[self.of[c] as usize] as usize))
    }

    /// The value of each vertex.
    pub fn pick<const N: usize>(&self, stream: &[[f32; N]]) -> Vec<[f32; N]> {
        self.first.iter().map(|&c| stream[c as usize]).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn corners_merge_only_when_each_attribute_has_the_same_bits() {
        let p = vec![
            [1.0f32],
            [1.0],
            [1.0],
            [0.0],
            [-0.0],
            [f32::from_bits(1.0f32.to_bits() + 1)],
        ];
        let uv = vec![
            [0.5f32, 0.0],
            [0.5, 0.0],
            [0.5, 1.0],
            [0.0, 0.0],
            [0.0, 0.0],
            [0.5, 0.0],
        ];
        let m = Merge::new(6, &[&p, &uv]);
        assert_eq!(
            m.of,
            [0, 0, 1, 2, 3, 4],
            "another UV, another zero, the next number"
        );
        assert_eq!(
            m.pick(&uv),
            [[0.5, 0.0], [0.5, 1.0], [0.0, 0.0], [0.0, 0.0], [0.5, 0.0]]
        );
        assert!(m.fits(&p) && m.fits(&uv));
        assert!(!m.fits(&vec![[0.0f32], [1.0], [0.0], [0.0], [0.0], [0.0]]));
        assert_eq!(Merge::new(0, &[&p]).of.len(), 0);
    }
}
