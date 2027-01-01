//! The size of an automatic raster, from the detail that a viewer loses, inside a
//! budget for the whole file.
//!
//! The export bakes a pattern of a solid material into a raster (`atlas.rs`). A count of
//! the texels in one repeat of the pattern does not say how large that raster must be. It sees
//! neither the contrast of the pattern, nor an edge that a `smoothstep` makes, nor whether the
//! detail is larger than a pixel. This module measures the difference that the eye sees
//! ([`loss`]), before any bake, and gives the memory and the bytes to the materials that
//! lose the most ([`spend`]).
//!
//! Every function here is a pure function of the design. The points are fixed, no clock is
//! read, and `libm` gives the powers, so the command and the browser choose the same sizes.

use crate::atlas::{self, area2, bary, group_of, interp2, interp3, project, Tri};
use crate::detail::Level as Detail;
use crate::texbake;
use std::collections::HashMap;

/// The limits of the rule.
///
/// The numbers are defaults that a later release can change.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Budget {
    /// The largest [`loss`] of a material that asks for nothing more, in steps of 8 bits.
    pub loss: f64,
    /// The graphics memory of the rasters of one file with their mip levels, in bytes.
    pub memory: u64,
    /// The bytes of those rasters in the file.
    pub file: u64,
    /// The most columns of one raster.
    pub side: u32,
    /// A material that loses less than [`Budget::loss`] at its first size can take a smaller one.
    pub shrinks: bool,
}

/// The graphics memory for each byte of the rasters in the file, in the budgets below.
pub const FILE_SHARE: u64 = 8;

/// The [`Budget::loss`] of `--texture-detail low`: twice the one of `standard`.
pub const LOSS_LOW: f64 = 10.0;
/// The [`Budget::loss`] of `--texture-detail high`: half the one of `standard`.
pub const LOSS_HIGH: f64 = 2.5;

impl Budget {
    /// An export with no target, or for a viewer: the full detail.
    pub const FULL: Budget = Budget {
        loss: 5.0,
        memory: 128 << 20,
        file: 16 << 20,
        side: texbake::FINE_MAX_PX,
        shrinks: false,
    };

    /// An export for a game engine, which shows many models at once. The engine makes every
    /// lower quality from the mip levels of this one, and none makes a higher one.
    pub const ENGINE: Budget = Budget {
        loss: 5.0,
        memory: 64 << 20,
        file: 16 << 20,
        side: 2048,
        shrinks: false,
    };

    /// These limits at `--texture-detail`. The budget of the file stays, so `high` asks for more
    /// and the report names what the budget holds back.
    pub fn at(self, detail: Detail) -> Budget {
        match detail {
            Detail::Low => Budget { loss: LOSS_LOW, shrinks: true, ..self },
            Detail::Standard => self,
            Detail::High => Budget { loss: LOSS_HIGH, ..self },
        }
    }
}

impl Default for Budget {
    fn default() -> Self {
        Budget::FULL
    }
}

/// The pixel of a close view, as a share of the diagonal of the model: the model is about
/// 1500 pixels long, which is a full screen.
pub const VIEW_PIXELS: f64 = 1500.0;

/// The points of [`loss`]. With 600, the loss of a hard edge moved by 10 % when the order
/// of the points changed, and that changed sizes.
const POINTS: usize = 1500;

/// The points of one pixel. They have different places along both axes, so an edge that moves
/// takes them one by one. A 3 × 3 grid gave a hard edge a third of the pixel at once, and a loss of
/// 30 for a texel of half a pixel.
const PIXEL_POINTS: usize = 16;

/// The tiles of [`file_bytes`], and the texels along one side of each.
const TILES: usize = 4;
const TILE: usize = 48;

/// The share of the loss that must stay at most, for each doubling of the texels. Without
/// it, fine noise that no raster holds would take the largest one for nothing. With four times
/// the texels, a hard edge keeps 0.7 of its loss and a smooth pattern 0.25; the limit is 0.81.
const WORTH: f64 = 0.9;

/// The value of a texture at a surface point: the triangle, the texture-space position and
/// the image coordinate.
pub type At<'a, T> = &'a (dyn Fn(&Tri, [f64; 3], [f64; 2]) -> T + Sync);

/// What one raster holds.
#[derive(Clone, Copy)]
pub enum Field<'a> {
    /// A linear colour; the raster holds sRGB.
    Colour(At<'a, [f64; 3]>),
    /// Up to three scalars, such as roughness and metallic.
    Data(At<'a, [f64; 3]>),
    /// The height of a bump; the raster holds normals. Then the roughness and the
    /// metallic value of the surface, which say how much of a slope the eye sees.
    Height(At<'a, f64>, At<'a, [f64; 2]>),
}

/// The lights of [`Field::Height`]: three directions, 45° from the normal.
const LIGHTS: [[f64; 3]; 3] = {
    const S: f64 = std::f64::consts::FRAC_1_SQRT_2;
    [[S, 0.0, S], [0.0, S, S], [-0.5, -0.5, S]]
};

/// The linear light that a surface with the normal `n` sends to a viewer above it from each
/// light. A flat surface gives 0.5, whatever its material, so only the change counts.
///
/// A dull surface follows Lambert. A metal shows the reflection of the light: the GGX lobe `D` at
/// the half vector, as glTF defines it. At 45° a slope changes that light about eight times as
/// much. With Lambert alone, the base plate of `stewart_platform` had a loss of 0.7 and looked
/// as soft as a paint with a loss of 15.
fn shade(n: [f64; 3], [roughness, metallic]: [f64; 2]) -> [f64; 3] {
    let a2 = roughness.clamp(0.05, 1.0).powi(4);
    let lobe = |c: f64| {
        let d = c.max(0.0) * c.max(0.0) * (a2 - 1.0) + 1.0;
        1.0 / (d * d)
    };
    LIGHTS.map(|l| {
        let dot = |v: [f64; 3]| n[0] * v[0] + n[1] * v[1] + n[2] * v[2];
        let dull = (dot(l) * std::f64::consts::FRAC_1_SQRT_2).max(0.0);
        let h = [l[0], l[1], l[2] + 1.0];
        let len = (h[0] * h[0] + h[1] * h[1] + h[2] * h[2]).sqrt();
        let gloss = 0.5 * lobe(dot(h) / len) / lobe(h[2] / len);
        dull + metallic.clamp(0.0, 1.0) * (gloss.min(1.0) - dull)
    })
}

fn normal(slope: [f64; 2]) -> [f64; 3] {
    let w = (slope[0] * slope[0] + slope[1] * slope[1] + 1.0).sqrt();
    [-slope[0] / w, -slope[1] / w, 1.0 / w]
}

/// One triangle in the plane of its chart, with the field read at a point of that plane.
struct Face<'a> {
    tri: &'a Tri,
    flat: [[f64; 2]; 3],
    a2: f64,
    /// The placed length of one metre along each axis of the chart.
    stretch: [f64; 2],
}

impl<'a> Face<'a> {
    fn new(tri: &'a Tri) -> Option<Face<'a>> {
        let (axis, _) = group_of(tri);
        let flat = tri.pos.map(|p| project(p, axis));
        let a2 = area2(&flat);
        if a2.abs() < 1e-18 {
            return None;
        }
        let at = |q| interp3(&tri.pos, bary(&flat, a2, q));
        let o = at([0.0; 2]);
        let len = |p: [f64; 3]| {
            let d = [p[0] - o[0], p[1] - o[1], p[2] - o[2]];
            (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt()
        };
        let stretch = [len(at([1.0, 0.0])), len(at([0.0, 1.0]))];
        Some(Face {
            tri,
            flat,
            a2,
            stretch,
        })
    }

    fn read<T>(&self, f: At<T>, q: [f64; 2]) -> T {
        let l = bary(&self.flat, self.a2, q);
        f(
            self.tri,
            interp3(&self.tri.tex, l),
            interp2(&self.tri.uv, l),
        )
    }

    /// The normal at `q` from the height `h`, by a central difference over `step`.
    fn normal(&self, h: At<f64>, q: [f64; 2], step: [f64; 2]) -> [f64; 3] {
        normal([0, 1].map(|a| {
            let (mut p, mut m) = (q, q);
            p[a] += 0.5 * step[a];
            m[a] -= 0.5 * step[a];
            texbake::slope_of(self.read(h, p) - self.read(h, m), step[a] * self.stretch[a])
        }))
    }

    /// The value of the texel of size `t` with its centre at `q`, as the bake makes it.
    fn texel(&self, f: Field, q: [f64; 2], t: [f64; 2]) -> [f64; 3] {
        match f {
            Field::Height(h, _) => self.normal(h, q, t),
            Field::Colour(f) | Field::Data(f) => {
                let mut m = [0.0; 3];
                for (dx, dy) in [(-0.25, -0.25), (0.25, -0.25), (-0.25, 0.25), (0.25, 0.25)] {
                    let s = self.read(f, [q[0] + dx * t[0], q[1] + dy * t[1]]);
                    for k in 0..3 {
                        m[k] += 0.25 * s[k];
                    }
                }
                m
            }
        }
    }
}

/// The point `i` of `n`, spread evenly over the area of a surface: its triangle, and its
/// place in the plane of the chart. `sums` is the running total of the areas.
fn point(sums: &[f64], i: usize, n: usize) -> (usize, [f64; 2]) {
    let total = sums.last().copied().unwrap_or(0.0);
    let pick = (i as f64 + 0.5) / n as f64 * total;
    let at = sums.partition_point(|s| *s < pick).min(sums.len() - 1);
    let (mut u, mut v) = (
        spread(i, 0.754_877_666_246_692_7),
        spread(i, 0.569_840_290_998_053_2),
    );
    if u + v > 1.0 {
        (u, v) = (1.0 - u, 1.0 - v);
    }
    (at, [u, v])
}

/// The value `i` of a sequence that fills 0 to 1 evenly.
fn spread(i: usize, step: f64) -> f64 {
    let v = (i as f64 + 0.5) * step;
    v - v.floor()
}

/// The surface that [`loss`] and [`file_bytes`] take their points from. No size of a raster
/// changes it, so a search makes it once.
pub struct Surface<'a> {
    tris: &'a [Tri],
    /// The triangles in an order that their places give, so that no result depends on the order
    /// of the parts.
    order: Vec<usize>,
    /// The running total of their areas in that order.
    sums: Vec<f64>,
}

impl<'a> Surface<'a> {
    pub fn new(tris: &'a [Tri]) -> Surface<'a> {
        let (order, sums) = areas(tris);
        Surface { tris, order, sums }
    }
}

fn areas(tris: &[Tri]) -> (Vec<usize>, Vec<f64>) {
    let mut order: Vec<usize> = (0..tris.len()).collect();
    order.sort_by(|&a, &b| {
        let (a, b) = (tris[a].pos.iter().flatten(), tris[b].pos.iter().flatten());
        let mut by_place = a.zip(b).map(|(x, y)| x.total_cmp(y));
        by_place
            .find(|o| o.is_ne())
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    let mut total = 0.0;
    let sums = order
        .iter()
        .map(|&i| {
            let t = &tris[i];
            let e = |a: usize| [0, 1, 2].map(|k| t.pos[a][k] - t.pos[0][k]);
            let (a, b) = (e(1), e(2));
            let c = [
                a[1] * b[2] - a[2] * b[1],
                a[2] * b[0] - a[0] * b[2],
                a[0] * b[1] - a[1] * b[0],
            ];
            total += 0.5 * (c[0] * c[0] + c[1] * c[1] + c[2] * c[2]).sqrt();
            total
        })
        .collect();
    (order, sums)
}

/// How much a raster loses of `f` for a viewer whose pixel covers `pixel` metres of the
/// surface: the RMS difference, over the area of `on`, between the field and the bilinear reading of
/// its raster, each averaged over the pixel. `texel[i]` is the size in metres of a texel on
/// triangle `i`. The unit is one step of an 8-bit channel. A height counts by the
/// light that its normals send back, so a height in itself has no weight.
pub fn loss(on: &Surface, texel: &[[f64; 2]], pixel: f64, f: Field) -> f64 {
    let Surface { tris, order, sums } = on;
    if sums.last().is_none_or(|s| *s <= 0.0) {
        return 0.0;
    }
    let step = [pixel / 3.0; 2];
    let at_point = |i: usize| -> f64 {
        let (at, [u, v]) = point(sums, i, POINTS);
        let at = order[at];
        let t = texel[at];
        if t[0].max(t[1]) <= 0.05 * pixel {
            return 0.0; // the pixel averages hundreds of texels
        }
        let Some(face) = Face::new(&tris[at]) else {
            return 0.0;
        };
        let p = interp2(&face.flat, [1.0 - u - v, u, v]);
        // the place of the point in the grid of texels
        let origin = [
            p[0] - spread(i, 0.819_172_513_396_164_5) * t[0],
            p[1] - spread(i, 0.671_043_606_703_789_3) * t[1],
        ];
        let mut grid: HashMap<(i64, i64), [f64; 3]> = HashMap::new();
        let mut cell = |c: (i64, i64)| {
            *grid.entry(c).or_insert_with(|| {
                let q = [origin[0] + c.0 as f64 * t[0], origin[1] + c.1 as f64 * t[1]];
                face.texel(f, q, t)
            })
        };
        // a normal becomes light before the pixel takes the mean
        let gloss = match f {
            Field::Height(_, gloss) => face.read(gloss, p),
            _ => [0.0; 2],
        };
        let light = |v: [f64; 3]| match f {
            Field::Height(..) => shade(v, gloss),
            _ => v,
        };
        let (mut truth, mut shown) = ([0.0; 3], [0.0; 3]);
        for k in 0..PIXEL_POINTS {
            let off = [
                (k as f64 + 0.5) / PIXEL_POINTS as f64,
                spread(k, 0.618_033_988_749_894_9),
            ];
            let q = [0, 1].map(|a| p[a] + (off[a] - 0.5) * pixel);
            let s = match f {
                Field::Height(h, _) => face.normal(h, q, step),
                Field::Colour(f) | Field::Data(f) => face.read(f, q),
            };
            let g = [(q[0] - origin[0]) / t[0], (q[1] - origin[1]) / t[1]];
            let (gx, gy) = (g[0].floor(), g[1].floor());
            let (fx, fy) = (g[0] - gx, g[1] - gy);
            let mut c = |dx: i64, dy: i64| cell((gx as i64 + dx, gy as i64 + dy));
            let (c00, c10, c01, c11) = (c(0, 0), c(1, 0), c(0, 1), c(1, 1));
            let r = [0, 1, 2].map(|k| {
                (c00[k] * (1.0 - fx) + c10[k] * fx) * (1.0 - fy)
                    + (c01[k] * (1.0 - fx) + c11[k] * fx) * fy
            });
            let (s, r) = (light(s), light(r));
            for k in 0..3 {
                truth[k] += s[k] / PIXEL_POINTS as f64;
                shown[k] += r[k] / PIXEL_POINTS as f64;
            }
        }
        let code = |v: f64| match f {
            Field::Data(_) => v,
            _ => texbake::srgb_code(v),
        };
        let d = (0..3)
            .map(|k| (code(truth[k]) - code(shown[k])).abs())
            .fold(0.0, f64::max);
        d * d
    };
    let mut each = vec![0.0; POINTS];
    atlas::each_block(&mut each, 32, |j, block| {
        for (k, d) in block.iter_mut().enumerate() {
            *d = at_point(32 * j + k);
        }
    });
    255.0 * (each.iter().sum::<f64>() / POINTS as f64).sqrt()
}

/// An estimate of the bytes of the raster of `f` in the file: a few small tiles of it, as PNG,
/// times the texels that the surface covers.
pub fn file_bytes(on: &Surface, texel: &[[f64; 2]], f: Field) -> u64 {
    let Surface { tris, order, sums } = on;
    if sums.last().is_none_or(|s| *s <= 0.0) {
        return 0;
    }
    let mut covered = 0.0;
    for (tri, t) in tris.iter().zip(texel) {
        let (axis, _) = group_of(tri);
        covered += 0.5 * area2(&tri.pos.map(|p| project(p, axis))).abs() / (t[0] * t[1]);
    }
    let mut rgb: Vec<u8> = Vec::with_capacity(3 * TILES * TILE * TILE);
    for i in 0..TILES {
        let (at, [u, v]) = point(sums, i, TILES);
        let at = order[at];
        let (t, face) = (texel[at], Face::new(&tris[at]));
        let Some(face) = face else { continue };
        let p = interp2(&face.flat, [1.0 - u - v, u, v]);
        let from = rgb.len();
        rgb.resize(from + 3 * TILE * TILE, 0);
        atlas::each_block(&mut rgb[from..], 3 * TILE, |y, row| {
            for (x, out) in row.chunks_mut(3).enumerate() {
                let half = 0.5 * TILE as f64;
                let q = [
                    p[0] + (x as f64 - half) * t[0],
                    p[1] + (y as f64 - half) * t[1],
                ];
                let c = face.texel(f, q, t);
                out.copy_from_slice(&match f {
                    Field::Colour(_) => c.map(texbake::srgb),
                    Field::Data(_) => c.map(texbake::linear8),
                    Field::Height(..) => c.map(|v| texbake::linear8(0.5 * v + 0.5)),
                });
            }
        });
    }
    let rows = rgb.len() / (3 * TILE);
    if rows == 0 {
        return 0;
    }
    let empty = crate::png::encode_rgb8(1, 1, &[0; 3]).len();
    let png = crate::png::encode_rgb8(TILE as u32, rows as u32, &rgb).len();
    (png.saturating_sub(empty) as f64 / (TILE * rows) as f64 * covered) as u64
}

/// The graphics memory of `images` rasters of `w × h` texels, with their mip levels.
pub fn memory_bytes(images: usize, w: u32, h: u32) -> u64 {
    images as u64 * u64::from(w) * u64::from(h) * 4 * 4 / 3
}

/// One size that a material can take.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Level {
    pub loss: f64,
    pub memory: u64,
    pub file: u64,
    /// True when its side is above the limit: it says what the material asks for, and
    /// no budget gives it.
    pub barred: bool,
}

/// What [`spend`] chose.
#[derive(Clone, Debug, PartialEq)]
pub struct Spent {
    /// The level of each material.
    pub level: Vec<usize>,
    /// The level that each material asked for and that a limit did not hold.
    pub refused: Vec<Option<usize>>,
    pub memory: u64,
    pub file: u64,
}

/// Choose a level for each material. `levels[i]` are the sizes of material `i`, from the smallest.
///
/// Every material starts at its smallest size. While a material loses more than the limit,
/// the step that takes away the most loss for its share of the budget goes first. The
/// share is that of the memory or of the file, whichever is larger. A step that
/// does not fit is refused, and a smaller one can still fit. The caller gives the
/// materials in a fixed order, which settles a tie.
pub fn spend(levels: &[Vec<Level>], budget: &Budget) -> Spent {
    spend_from(levels, &vec![0; levels.len()], budget)
}

/// [`spend`] where the material `i` starts at the level `start[i]`. When the materials together
/// need more than the memory of the budget, the step down that costs the least detail for its
/// memory goes first, until they fit or each one has its smallest size.
pub fn spend_from(levels: &[Vec<Level>], start: &[usize], budget: &Budget) -> Spent {
    let at = |f: fn(&Level) -> u64| levels.iter().zip(start).map(|(l, &i)| f(&l[i])).sum();
    let mut out = Spent {
        level: start.to_vec(),
        refused: vec![None; levels.len()],
        memory: at(|l| l.memory),
        file: at(|l| l.file),
    };
    while out.memory > budget.memory {
        let step = |i: usize| {
            let below = out.level[i].checked_sub(1)?;
            let (now, less) = (levels[i][out.level[i]], levels[i][below]);
            let saved = now.memory.saturating_sub(less.memory).max(1);
            // no loss below the limit counts, as in the steps up
            let lost = less.loss.max(budget.loss) - now.loss.max(budget.loss);
            Some((lost / saved as f64, i))
        };
        // among steps that cost nothing, the first material goes down first
        let next = (0..levels.len()).filter_map(step).min_by(|a, b| a.0.total_cmp(&b.0));
        let Some((_, i)) = next else {
            break;
        };
        let (now, less) = (levels[i][out.level[i]], levels[i][out.level[i] - 1]);
        out.memory = out.memory - now.memory + less.memory;
        out.file = out.file - now.file + less.file;
        out.level[i] -= 1;
    }
    loop {
        let mut best: Option<(f64, usize, usize, u64, u64)> = None;
        out.refused = vec![None; levels.len()];
        for (i, l) in levels.iter().enumerate() {
            let now = l[out.level[i]];
            if now.loss <= budget.loss {
                continue;
            }
            for (j, next) in l.iter().enumerate().skip(out.level[i] + 1) {
                let more = next.memory as f64 / now.memory.max(1) as f64;
                if next.loss > now.loss * libm::pow(WORTH, libm::log2(more)) {
                    continue;
                }
                let memory = out.memory - now.memory + next.memory;
                let file = out.file - now.file + next.file;
                if next.barred || memory > budget.memory || file > budget.file {
                    // the smallest one that is good enough is what the material asked for
                    if out.refused[i].is_none_or(|r: usize| l[r].loss > budget.loss) {
                        out.refused[i] = Some(j);
                    }
                    continue;
                }
                let share = |new: u64, old: u64, all: u64| {
                    new.saturating_sub(old) as f64 / all.max(1) as f64
                };
                let cost = share(next.memory, now.memory, budget.memory)
                    .max(share(next.file, now.file, budget.file))
                    .max(1e-9);
                // no credit for a loss below the limit
                let gain = (now.loss - next.loss.max(budget.loss)) / cost;
                if best.is_none_or(|b| gain > b.0) {
                    best = Some((gain, i, j, memory, file));
                }
            }
        }
        let Some((_, i, j, memory, file)) = best else {
            return out;
        };
        out.level[i] = j;
        (out.memory, out.file) = (memory, file);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::atlas::Atlas;

    /// A square of `side` metres in the plane Z = 0, as part `part`, moved by `x`.
    fn square(part: usize, side: f64, x: f64) -> Vec<Tri> {
        let p = |a: f64, b: f64| [x + a * side, b * side, 0.0];
        let (a, b, c, d) = (p(0.0, 0.0), p(1.0, 0.0), p(1.0, 1.0), p(0.0, 1.0));
        [[a, b, c], [a, c, d]]
            .into_iter()
            .map(|pos| Tri {
                part,
                pos,
                tex: pos,
                uv: [[0.0; 2]; 3],
                normal: crate::texbake::face_normal(&pos, false),
                decal: [[0.0; 2]; 3],
            })
            .collect()
    }

    /// Stripes along X: `n` for each metre, between the linear values `lo` and `hi`.
    fn stripes(n: f64, lo: f64, hi: f64) -> impl Fn(&Tri, [f64; 3], [f64; 2]) -> [f64; 3] + Sync {
        move |_, p, _| {
            [if (p[0] * n).rem_euclid(1.0) < 0.5 {
                lo
            } else {
                hi
            }; 3]
        }
    }

    fn of(tris: &[Tri], texel: f64, pixel: f64, f: Field) -> f64 {
        loss(&Surface::new(tris), &vec![[texel; 2]; tris.len()], pixel, f)
    }

    #[test]
    fn the_loss_follows_the_contrast_the_texel_and_the_pixel() {
        let t = square(0, 1.0, 0.0);
        let (flat, strong, weak) = (
            stripes(40.0, 0.5, 0.5),
            stripes(40.0, 0.0, 1.0),
            stripes(40.0, 0.5, 0.52),
        );
        let pixel = 1.0 / VIEW_PIXELS;
        assert_eq!(of(&t, 0.004, pixel, Field::Colour(&flat)), 0.0);
        let coarse = of(&t, 0.004, pixel, Field::Colour(&strong));
        let fine = of(&t, 0.001, pixel, Field::Colour(&strong));
        assert!(coarse > 30.0 && fine < 0.7 * coarse, "{coarse} {fine}");
        // the same stripes with little contrast lose nothing that anybody sees
        assert!(of(&t, 0.004, pixel, Field::Colour(&weak)) < 1.0);
        // a pixel that covers many texels
        assert!(of(&t, 0.004, 0.05, Field::Colour(&strong)) < 0.1 * coarse);
    }

    #[test]
    fn the_loss_depends_on_neither_the_unit_nor_the_order_of_the_parts() {
        let (small, large) = (square(0, 1.0, 0.0), square(0, 8.0, 0.0));
        let (f, g) = (stripes(40.0, 0.0, 1.0), stripes(5.0, 0.0, 1.0));
        let a = of(&small, 0.004, 0.001, Field::Colour(&f));
        let b = of(&large, 0.032, 0.008, Field::Colour(&g));
        assert!((a - b).abs() < 1e-6, "{a} {b}");

        let two = [square(0, 1.0, 0.0), square(1, 0.5, 3.0)].concat();
        let back = [square(0, 0.5, 3.0), square(1, 1.0, 0.0)].concat();
        let l = |t: &[Tri]| of(t, 0.004, 0.001, Field::Colour(&f)).to_bits();
        assert_eq!(l(&two), l(&back));
    }

    #[test]
    fn a_height_counts_by_its_slope() {
        let t = square(0, 0.1, 0.0);
        let wave = |lo: f64, amp: f64, n: f64| {
            move |_: &Tri, p: [f64; 3], _: [f64; 2]| {
                let x = (p[0] * n).rem_euclid(1.0);
                lo + amp * (2.0 * x - 1.0).abs()
            }
        };
        let dull = |_: &Tri, _: [f64; 3], _: [f64; 2]| [0.4, 0.0];
        let metal = |_: &Tri, _: [f64; 3], _: [f64; 2]| [0.4, 1.0];
        let l = |h: At<f64>| of(&t, 0.0004, 0.0001, Field::Height(h, &dull));
        let (steep, shallow, raised) = (
            wave(0.0, 1.0, 1000.0),
            wave(0.0, 0.01, 1000.0),
            wave(0.5, 0.01, 1000.0),
        );
        assert!(l(&steep) > 20.0, "{}", l(&steep));
        assert!(l(&shallow) < 5.0, "{}", l(&shallow));
        assert!((l(&shallow) - l(&raised)).abs() < 1e-6);
        // a metal shows the same small slope more than a paint
        let shiny = of(&t, 0.0004, 0.0001, Field::Height(&shallow, &metal));
        assert!(shiny > 4.0 * l(&shallow), "{shiny} {}", l(&shallow));
    }

    #[test]
    fn the_estimate_of_the_file_is_near_the_png() {
        let t = square(0, 1.0, 0.0);
        // a value with no pattern at any scale, and stripes
        let noise = |_: &Tri, p: [f64; 3], _: [f64; 2]| {
            let v = (p[0] * 91_733.1 + p[1] * 47_111.7) * (1.0 + p[0] * p[1]);
            [v - v.floor(); 3]
        };
        let lines = stripes(40.0, 0.1, 0.9);
        for (f, over) in [(&noise as At<[f64; 3]>, 1.2), (&lines, 40.0)] {
            let lay = Atlas::layout_texel(&t, &[[500.0; 3]], 1024, 1024);
            let raster = lay.bake_linear(&t, |t, p, uv| f(t, p, uv));
            let real = crate::atlas::encode(&raster, lay.size, true).png().len() as f64;
            let guess = file_bytes(&Surface::new(&t), &lay.texel, Field::Colour(f)) as f64;
            // a tile cannot show that a pattern repeats, so the estimate can be too high
            assert!(guess > 0.8 * real && guess < over * real, "{guess} {real}");
        }
    }

    #[test]
    fn a_larger_layout_makes_every_texel_shorter() {
        let t = [square(0, 1.0, 0.0), square(1, 0.2, 2.0)].concat();
        let base = Atlas::layout(&t, &[4000.0, 9000.0], None, 1024);
        // Part 1 has a pattern along X only, and part 0 one that is tight along Y.
        let axes = [[1000.0, 90_000.0, 0.0], [5000.0, 0.0, 0.0]];
        let next = Atlas::grown(&crate::atlas::Unwrap::new(&t), &axes, &[4000.0, 9000.0], 2048, 2048);
        assert_eq!((next.size, next.rows), (2048, 2048));
        for (i, (a, b)) in base.texel.iter().zip(&next.texel).enumerate() {
            assert!(b[0] <= 0.55 * a[0], "triangle {i}: {a:?} {b:?}");
        }
        // both axes of part 0 shrink alike, and part 1 gives room away along Y
        assert!((next.texel[0][0] - next.texel[0][1]).abs() < 1e-12);
        assert!(next.texel[2][1] > 7.9 * next.texel[2][0]);
    }

    fn level(loss: f64, memory: u64, file: u64) -> Level {
        Level {
            loss,
            memory,
            file,
            barred: false,
        }
    }

    #[test]
    fn the_budget_goes_to_the_material_that_loses_the_most() {
        let b = Budget {
            shrinks: false,
            loss: 5.0,
            memory: 60,
            file: 100,
            side: 4096,
        };
        let sizes = |a: f64, b: f64, c: f64| vec![level(a, 5, 1), level(b, 20, 4), level(c, 40, 8)];
        let all = [
            sizes(4.0, 1.0, 0.0),
            sizes(9.0, 3.0, 1.0),
            sizes(20.0, 9.0, 4.0),
        ];
        let s = spend(&all, &b);
        // the first one loses nothing that anybody sees; the budget holds one large step
        assert_eq!(s.level, [0, 1, 1]);
        assert_eq!((s.memory, s.file), (45, 9));
        assert_eq!(s.refused, [None, None, Some(2)]);
        // the order of the materials changes nothing
        let back: Vec<_> = all.iter().rev().cloned().collect();
        let r = spend(&back, &b);
        assert_eq!(r.level, [1, 1, 0]);
        // with room, each one gets the smallest size that is good enough
        let wide = Budget { memory: 1000, ..b };
        assert_eq!(spend(&all, &wide).level, [0, 1, 2]);
    }

    #[test]
    fn a_small_budget_takes_the_detail_that_costs_the_least() {
        let b = Budget {
            shrinks: false,
            loss: 5.0,
            memory: 60,
            file: 100,
            side: 4096,
        };
        let sizes = |a: f64, b: f64, c: f64| vec![level(a, 5, 1), level(b, 20, 4), level(c, 80, 8)];
        // the first one loses nothing that a viewer sees, and the second one loses more
        let all = [sizes(4.0, 2.0, 1.0), sizes(30.0, 9.0, 3.0), sizes(20.0, 8.0, 4.0)];
        let s = spend_from(&all, &[1, 1, 1], &b);
        assert_eq!((s.level, s.memory), (vec![1, 1, 1], 60));
        let small = Budget { memory: 45, ..b };
        let s = spend_from(&all, &[1, 1, 1], &small);
        assert_eq!((s.level, s.memory, s.file), (vec![0, 1, 1], 45, 9));
        assert_eq!(s.refused, [None, Some(2), Some(2)]);
        // no size fits, so each one has its smallest, and the total says that it is over
        let none = Budget { memory: 10, ..b };
        let s = spend_from(&all, &[1, 1, 1], &none);
        assert_eq!((s.level, s.memory), (vec![0, 0, 0], 15));
    }

    #[test]
    fn the_file_is_a_limit_of_its_own() {
        let b = Budget {
            shrinks: false,
            loss: 5.0,
            memory: 1000,
            file: 30,
            side: 4096,
        };
        // noise: much of the file, little of the memory
        let noise = vec![level(9.0, 5, 8), level(4.0, 20, 32)];
        let lines = vec![level(9.0, 5, 1), level(4.0, 20, 2)];
        let s = spend(&[noise.clone(), lines], &b);
        assert_eq!((s.level, s.refused), (vec![0, 1], vec![Some(1), None]));
        // a side above the limit is never taken, and the material still asks for it
        let mut tall = vec![level(9.0, 5, 1), level(4.0, 20, 2)];
        tall[1].barred = true;
        let s = spend(&[tall], &b);
        assert_eq!((s.level, s.refused), (vec![0], vec![Some(1)]));
        // a step that takes nothing away is not worth its texels, and is not asked for
        let grain = vec![level(9.0, 5, 1), level(8.9, 20, 2)];
        let s = spend(&[grain], &b);
        assert_eq!((s.level, s.refused), (vec![0], vec![None]));
    }
}
