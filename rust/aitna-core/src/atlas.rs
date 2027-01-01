//! The bake UNWRAP: one material's triangles, over every part that carries it,
//! laid out in one raster so that no two surface points share a texel
//! (composed-surface-appearance plan §10.1).
//!
//! # Why a unique unwrap
//!
//! A procedural leaf under `uv:box` reads the texture-space POSITION (the
//! SOLID reading, ruling S1). A tile baked once per material cannot hold a
//! field of position: two faces that the box projection maps onto one square
//! would show one texel for two different points. That is the mirrored patch
//! the measurement found on a cylinder wall (`tools/render_parity_REPORT.md`).
//! So each texel of an atlas belongs to ONE triangle, and the bake evaluates
//! the tree at that texel's own surface point.
//!
//! # The method
//!
//! `aitna/bpy/bake.py` is the twin of every step, on the Blender mesh.
//!
//! 1. **Groups.** A triangle's group is its part and the dominant axis of its
//!    normal, with the sign: six groups per part, the groups of
//!    [`crate::texbake::box_uv`] with `+` and `−` apart.
//! 2. **Projection.** A group projects on the plane of its axis, in metres of
//!    the placed mesh: `±X` reads `(y, z)`, `±Y` reads `(x, z)`, `±Z` reads
//!    `(x, y)`.
//! 3. **Charts, and the fold.** A group of a non-convex part can FOLD: two of
//!    its triangles overlap in its plane (the inner and outer floor of a `U`
//!    profile). The unwrap detects each fold with a separating-axis test and
//!    opens a new chart for the triangle that overlaps, so the fold never
//!    shares a texel. [`Atlas::folds`] counts them.
//!    Two surfaces that do not touch can lie side by side in the plane with no gap (the top of a boss and
//!    the floor round it). A filter would read one in the other, so they take charts of their own, unless
//!    [`APART`] texels lie between them.
//!    A chart of far pieces is then cut at the empty strips between them ([`Chart::pieces`]), when the
//!    raster gets finer or smaller by it ([`Fit::better_than`]). No cut goes through a face.
//! 4. **Packing.** Each chart takes a rectangle of `extent · density · λ`
//!    texels plus a margin of [`MARGIN`] texels on each side, in shelves by
//!    height. `density` is the texel density each part asks for; `λ` is the
//!    largest scale at which every chart fits in the atlas.
//! 5. **Raster.** Each texel whose centre lies in a triangle takes that
//!    triangle; the bake evaluates the tree at the texel's surface point
//!    (2 × 2 sub-samples below 1024 texels, as [`crate::texbake::bake`]).
//! 6. **The skirt.** Each of the [`MARGIN`] texels round a chart takes the triangle beside it,
//!    and the bake evaluates the tree in the plane of that triangle, past its edge. So a
//!    filtered read at the edge of a chart mixes two values of the field, and a hard line of
//!    a pattern goes over the edge with no cut. Before this step the margin held a copy of
//!    the last texels (AF-476).
//! 7. **Dilation.** A texel that no step above reaches takes the mean of its baked neighbours,
//!    [`MARGIN`] rings deep, and the rest of the atlas takes the mean of the baked texels.
//!
//! # The coordinate convention
//!
//! [`Atlas::corner_uv`] is in glTF's convention: `u` runs right and `v` runs
//! DOWN the image, and `(u, v) = (x / N, y / N)` for the pixel coordinate
//! `(x, y)` with `(0, 0)` at the top-left corner of the first texel. Row `j` of
//! the [`crate::texbake::Image`] is the texel row whose centre is at
//! `y = j + ½`. So the writer stores `corner_uv` as it is, with no `1 − v`,
//! and a texel holds the field at the surface point that samples it.

// The per-axis loops index two or three arrays at once; an iterator form
// would hide which axis each line reads.
#![allow(clippy::needless_range_loop)]

use crate::texbake::{self, Image};
use std::collections::{BTreeMap, HashMap};
use std::sync::OnceLock;

/// The texel margin around each chart, on each side.
pub const MARGIN: u32 = 4;

/// The smallest automatic atlas.
pub const MIN_PX: u32 = 256;

/// The sub-samples per texel axis of a bake: 2 × 2 at every atlas size. A hard
/// mask (a narrow `smoothstep`) aliases at one sample per texel, and two
/// realizers whose texel centres differ alias differently.
pub const SUBSAMPLES: u32 = 2;

/// One triangle of the material.
#[derive(Clone, Debug)]
pub struct Tri {
    /// The index of the part, in the caller's order (the key of `density`).
    pub part: usize,
    /// The corners in the PLACED frame of the realized mesh: the unwrap lays
    /// these out.
    pub pos: [[f64; 3]; 3],
    /// The corners in TEXTURE space (R13, R18): the field reads these.
    pub tex: [[f64; 3]; 3],
    /// The corners' image coordinate (column, row from the top, as a fraction)
    /// for an image leaf: the projection of the finish's mode.
    pub uv: [[f64; 2]; 3],
    /// The outward unit normal in texture space (`texbake::face_normal`).
    pub normal: [f64; 3],
    /// The corners' coordinate in the raster of the decals of the material, `v` down. A
    /// material with no decal does not read it.
    pub decal: [[f64; 2]; 3],
}

impl Tri {
    /// The raster coordinate of the decals at the texture-space point `p` of the triangle.
    pub fn decal_at(&self, p: [f64; 3]) -> [f64; 2] {
        let sub = |a: [f64; 3], b: [f64; 3]| [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
        let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
        let [a, b, c] = self.tex;
        let (e, f, d) = (sub(b, a), sub(c, a), sub(p, a));
        let (ee, ef, ff) = (dot(e, e), dot(e, f), dot(f, f));
        let area = ee * ff - ef * ef;
        if area <= 0.0 {
            return self.decal[0];
        }
        let (de, df) = (dot(d, e), dot(d, f));
        let (s, t) = ((ff * de - ef * df) / area, (ee * df - ef * de) / area);
        let [a, b, c] = self.decal;
        [0, 1].map(|k| a[k] + s * (b[k] - a[k]) + t * (c[k] - a[k]))
    }
}

/// The layout of one material's atlas. See the module documentation.
#[derive(Clone, Debug)]
pub struct Atlas {
    /// The columns of the raster. A square atlas has `size × size` texels.
    pub size: u32,
    /// The rows of the raster: `size`, or fewer for a layout by texel length
    /// ([`Atlas::layout_texel`]), which drops the empty part of the square.
    pub rows: u32,
    /// The sub-samples of [`Atlas::bake_linear`] along `u` and along `v`.
    subsamples: [u32; 2],
    /// Per triangle, per corner: the atlas coordinate (glTF convention).
    pub corner_uv: Vec<[[f64; 2]; 3]>,
    /// The number of charts.
    pub charts: usize,
    /// The factor `λ` on the texel density the trees asked for. At `λ ≥ 1` the
    /// atlas holds the whole ask. Below 1 the atlas size cap shrank every chart
    /// by this factor, and a fine grain bakes soft by the same factor.
    pub scale: f64,
    /// The share of the texels that show each pattern ([`density_axes`]) on its worst
    /// axis; 1 when all of them are there. The caller sets it.
    pub pattern_held: f64,
    /// Do the texels that no triangle covers take the colour of the nearest charts, and not the
    /// mean of the raster? A raster with a decal needs it: the mean holds the colour of the
    /// label, and a small mip shows it at the edge of each chart. The caller sets it.
    pub spread: bool,
    /// The number of triangles that overlapped their group in its plane and
    /// took a new chart.
    pub folds: usize,
    /// Per triangle: the size of its texels along the two axes of its chart, in metres.
    pub texel: Vec<[f64; 2]>,
    /// Per texel, the triangle whose interior holds the texel centre. Empty in a sketch
    /// ([`Atlas::sketch`]).
    cover: Vec<u32>,
}

const NONE: u32 = u32::MAX;

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

/// The group of a triangle: its dominant normal axis and the sign of the
/// normal on it. The tie order is that of `texbake::box_project`.
pub(crate) fn group_of(t: &Tri) -> (u8, bool) {
    let n = cross(sub(t.pos[1], t.pos[0]), sub(t.pos[2], t.pos[0]));
    let axis = if n[0].abs() >= n[1].abs() && n[0].abs() >= n[2].abs() {
        0
    } else if n[1].abs() >= n[2].abs() {
        1
    } else {
        2
    };
    (axis, n[axis as usize] >= 0.0)
}

pub(crate) fn project(p: [f64; 3], axis: u8) -> [f64; 2] {
    match axis {
        0 => [p[1], p[2]],
        1 => [p[0], p[2]],
        _ => [p[0], p[1]],
    }
}

pub(crate) fn area2(t: &[[f64; 2]; 3]) -> f64 {
    (t[1][0] - t[0][0]) * (t[2][1] - t[0][1]) - (t[2][0] - t[0][0]) * (t[1][1] - t[0][1])
}

/// The connected surface of each of the triangles `ids`, by its smallest index in `ids`. Two triangles are
/// connected when they share a corner of the mesh.
fn surfaces(tris: &[Tri], ids: &[usize]) -> Vec<usize> {
    fn root(up: &mut [usize], mut i: usize) -> usize {
        while up[i] != i {
            up[i] = up[up[i]];
            i = up[i];
        }
        i
    }
    let mut up: Vec<usize> = (0..ids.len()).collect();
    let mut at: HashMap<[u64; 3], usize> = HashMap::new();
    for (k, &i) in ids.iter().enumerate() {
        for p in tris[i].pos {
            // `+ 0.0` gives -0 and 0 one key
            let other = *at.entry(p.map(|v| (v + 0.0).to_bits())).or_insert(k);
            let (a, b) = (root(&mut up, k), root(&mut up, other));
            up[a.max(b)] = a.min(b);
        }
    }
    (0..ids.len()).map(|k| root(&mut up, k)).collect()
}

/// The distance in the plane that two surfaces of one chart keep, in texels: a margin for each.
const APART: f64 = (2 * MARGIN) as f64;

/// True when the interiors of the 2-D triangles `a` and `b` overlap by more
/// than `eps` along every edge normal (the separating-axis test). Two triangles
/// that share an edge or a corner do not overlap.
fn overlaps(a: &[[f64; 2]; 3], b: &[[f64; 2]; 3], eps: f64) -> bool {
    for tri in [a, b] {
        for k in 0..3 {
            let (p, q) = (tri[k], tri[(k + 1) % 3]);
            let n = [q[1] - p[1], p[0] - q[0]];
            let len = (n[0] * n[0] + n[1] * n[1]).sqrt();
            if len == 0.0 {
                continue;
            }
            let span = |t: &[[f64; 2]; 3]| {
                let mut lo = f64::INFINITY;
                let mut hi = f64::NEG_INFINITY;
                for c in t {
                    let d = (c[0] * n[0] + c[1] * n[1]) / len;
                    lo = lo.min(d);
                    hi = hi.max(d);
                }
                (lo, hi)
            };
            let (alo, ahi) = span(a);
            let (blo, bhi) = span(b);
            if ahi <= blo + eps || bhi <= alo + eps {
                return false;
            }
        }
    }
    true
}

/// The texels per metre on the two axes of a chart, from what the patterns ask for on each;
/// 0 is an axis with no pattern. `least` keeps some texels in a chart with no pattern.
///
/// Texels are SQUARE when both axes have a pattern. A viewer with no anisotropic filter
/// reads the mip level of the finer axis on both, so a long texel blurs each pattern along
/// it at a distance. With no pattern on one axis there is nothing to blur, and
/// [`LONG_TEXEL`] saves the room.
fn chart_density(k: [f64; 2], least: f64) -> [f64; 2] {
    let most = k[0].max(k[1]);
    k.map(|v| if v > 0.0 { most } else { most / LONG_TEXEL }.max(least))
}

/// How much longer a texel is along an axis with no pattern.
const LONG_TEXEL: f64 = 8.0;

struct Chart {
    tris: Vec<usize>,
    lo: [f64; 2],
    hi: [f64; 2],
}

impl Chart {
    fn empty() -> Chart {
        Chart { tris: Vec::new(), lo: [f64::INFINITY; 2], hi: [f64::NEG_INFINITY; 2] }
    }

    fn add(&mut self, i: usize, t: &[[f64; 2]; 3]) {
        self.tris.push(i);
        for q in t {
            for a in 0..2 {
                self.lo[a] = self.lo[a].min(q[a]);
                self.hi[a] = self.hi[a].max(q[a]);
            }
        }
    }

    /// The chart cut at each empty strip across it that is wider than the share `part` of its
    /// longer side. A strip holds no triangle, so a cut makes no seam on a face, and the pieces do not
    /// depend on how the two kernels cut a face into triangles.
    fn pieces(&self, flat: &[[[f64; 2]; 3]], part: f64) -> Vec<Chart> {
        let gap = part * (self.hi[0] - self.lo[0]).max(self.hi[1] - self.lo[1]);
        let mut done = Vec::new();
        // a chart, and the number of axes in a row that gave no cut
        let mut open = vec![(self.tris.clone(), 0usize, 0u8)];
        while let Some((mut tris, axis, still)) = open.pop() {
            if still == 2 {
                let mut c = Chart::empty();
                tris.sort_unstable();
                tris.iter().for_each(|&i| c.add(i, &flat[i]));
                done.push(c);
                continue;
            }
            let span = |i: usize| {
                let v = flat[i].map(|q| q[axis]);
                (v[0].min(v[1]).min(v[2]), v[0].max(v[1]).max(v[2]))
            };
            tris.sort_by(|&a, &b| span(a).0.total_cmp(&span(b).0).then(a.cmp(&b)));
            let (mut end, mut cuts) = (f64::INFINITY, vec![0]);
            for (k, &i) in tris.iter().enumerate() {
                let (lo, hi) = span(i);
                if lo > end + gap {
                    cuts.push(k);
                }
                end = if k == 0 { hi } else { end.max(hi) };
            }
            cuts.push(tris.len());
            let still = if cuts.len() > 2 { 0 } else { still };
            // the pieces come out in the order of the axis
            for w in cuts.windows(2).rev() {
                open.push((tris[w[0]..w[1]].to_vec(), 1 - axis, still + 1));
            }
        }
        done
    }
}

/// The widths of the strips that [`Chart::pieces`] cuts at, as shares of the chart, the widest
/// first. They are no round numbers: a gap of an eighth is common in a model, and there the rounding
/// of the two kernels would decide.
const GAPS: [f64; 3] = [0.13, 0.017, 0.0023];

/// More pieces than this stay together: each one costs its margin, and the search reads them all.
const MAX_CHARTS: usize = 4096;

/// The distances that [`Group::open`] can keep between two surfaces of one chart, as shares of the group. The
/// last one gives each surface charts of its own.
const CLEAR: [f64; 5] = [1.0 / 256.0, 1.0 / 64.0, 1.0 / 16.0, 0.25, f64::INFINITY];

/// The triangles of one part with one dominant axis of the normal, and one sign of it.
struct Group {
    part: usize,
    axis: u8,
    /// The longest side of the group, in metres.
    ext: f64,
    ids: Chart,
    /// The connected surface of each triangle ([`surfaces`]).
    own: Vec<usize>,
    /// The charts for each choice of [`CLEAR`] and [`GAPS`], each made one time.
    made: Vec<OnceLock<Vec<Chart>>>,
}

impl Group {
    /// The charts of the group, and the number of folds. A triangle takes the first chart that it does not
    /// overlap. A chart holds two surfaces only when more than `clear` metres are between them; at `None` no
    /// distance counts.
    fn open(&self, flat: &[[[f64; 2]; 3]], clear: Option<f64>) -> (Vec<Chart>, usize) {
        let (ids, ext, lo) = (&self.ids.tris, self.ext, self.ids.lo);
        let eps = 1e-9 * ext;
        // A coarse grid over the group's extent: cell → the triangles that
        // touch it, each with its chart, for the overlap test.
        let g = ((ids.len() as f64).sqrt().ceil()).clamp(1.0, 128.0);
        let cell = ext / g;
        let side = g as usize + 2;
        let mut grid: Vec<Vec<(usize, usize)>> = vec![Vec::new(); side * side];
        // the cells within the distance `grow` of a triangle
        let cells_of = |t: &[[f64; 2]; 3], grow: f64| {
            let ix = |v: f64, a: usize| (((v - lo[a]) / cell).floor() as usize).min(side - 1);
            let span = |a: usize| {
                let v = t.map(|c| c[a]);
                let (lo, hi) = (v[0].min(v[1]).min(v[2]), v[0].max(v[1]).max(v[2]));
                ix(lo - grow, a)..=ix(hi + grow, a)
            };
            let ys = span(1);
            span(0).flat_map(move |cx| ys.clone().map(move |cy| cx * side + cy)).collect::<Vec<_>>()
        };
        // the surfaces one after the other, or the whole group as one
        let mut runs: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
        for (&i, &own) in ids.iter().zip(&self.own) {
            runs.entry(if clear.is_some() { own } else { 0 }).or_default().push(i);
        }
        let mut charts: Vec<Chart> = Vec::new();
        let mut folds = 0usize;
        for run in runs.values() {
            // the charts that hold another surface too close to this one
            let clear = clear.unwrap_or(0.0);
            let mut near = vec![clear == f64::INFINITY; charts.len()];
            for &i in run {
                if clear == 0.0 || near.iter().all(|n| *n) {
                    break;
                }
                for &(c, o) in cells_of(&flat[i], clear).iter().flat_map(|&at| &grid[at]) {
                    near[c] = near[c] || overlaps(&flat[i], &flat[o], -clear);
                }
            }
            for &i in run {
                let t = flat[i];
                let degenerate = area2(&t).abs() <= 1e-24 * ext * ext;
                let cs = cells_of(&t, 0.0);
                // The first chart of the group that `t` does not overlap.
                let mut clash = near.clone();
                clash.resize(charts.len(), false);
                if !degenerate {
                    for &(c, o) in cs.iter().flat_map(|&at| &grid[at]) {
                        clash[c] = clash[c] || overlaps(&t, &flat[o], eps);
                    }
                }
                let ci = clash.iter().position(|hit| !hit).unwrap_or(charts.len());
                if ci == charts.len() {
                    folds += usize::from(ci > 0);
                    charts.push(Chart::empty());
                }
                charts[ci].add(i, &t);
                for at in cs {
                    grid[at].push((ci, i));
                }
            }
        }
        (charts, folds)
    }

    /// The charts at `level` (0, or a place in [`CLEAR`] plus 1), cut by `cut` (0, or a place in [`GAPS`] plus 1).
    fn charts(&self, flat: &[[[f64; 2]; 3]], level: usize, cut: usize) -> &[Chart] {
        self.made[level * (GAPS.len() + 1) + cut].get_or_init(|| match cut {
            0 => self.open(flat, level.checked_sub(1).map(|l| CLEAR[l] * self.ext)).0,
            _ => self.charts(flat, level, 0).iter().flat_map(|c| c.pieces(flat, GAPS[cut - 1])).collect(),
        })
    }

    /// The first level that keeps [`APART`] texels between two surfaces, at `k` texels per metre.
    fn level(&self, k: f64) -> usize {
        if self.own.iter().all(|s| *s == 0) {
            return 0;
        }
        1 + CLEAR.iter().position(|c| c * self.ext * k >= APART).unwrap_or(CLEAR.len() - 1)
    }
}

/// The charts of a set of triangles, in metres. No density and no size changes them, and the
/// fold test is most of the work of a layout, so a search over sizes makes them once.
pub struct Unwrap {
    /// The corners of each triangle in the plane of its chart.
    flat: Vec<[[f64; 2]; 3]>,
    groups: Vec<Group>,
    folds: usize,
}

/// How [`Atlas::build`] chooses the size of the raster.
struct Sizing {
    fixed: Option<u32>,
    max_px: u32,
    max_rows: u32,
    by_texel: bool,
}

/// A raster that holds each chart: its columns and rows, the scale and the place of each chart.
struct Fit {
    n: u32,
    rows: u32,
    lam: f64,
    at: Vec<(u32, u32)>,
}

impl Fit {
    /// Is this raster nearer to the density that the author asked for, or smaller with that
    /// density, or finer at the same size? One hundredth is no difference.
    fn better_than(&self, other: &Fit) -> bool {
        const MORE: f64 = 1.01;
        let (a, b) = (self.lam.min(1.0), other.lam.min(1.0));
        if a > b * MORE || b > a * MORE {
            return a > b;
        }
        let texels = |f: &Fit| u64::from(f.n) * u64::from(f.rows);
        match texels(self).cmp(&texels(other)) {
            std::cmp::Ordering::Equal => self.lam > other.lam * MORE,
            by_size => by_size.is_lt(),
        }
    }
}

impl Sizing {
    /// The raster of `charts`. An automatic size comes from their area, and a long thin chart can need
    /// more: it grows for that up to `most` columns.
    fn fit(&self, charts: &[&Chart], ks: &[[f64; 2]], most: u32) -> Fit {
        let mut n = self.fixed.unwrap_or_else(|| {
            let area: f64 = charts
                .iter()
                .zip(ks)
                .map(|(c, k)| {
                    ((c.hi[0] - c.lo[0]) * k[0] + f64::from(2 * MARGIN))
                        * ((c.hi[1] - c.lo[1]) * k[1] + f64::from(2 * MARGIN))
                })
                .sum();
            let side = (area.sqrt() * 1.25).ceil().min(f64::from(self.max_px)) as u32;
            side.max(1)
                .next_power_of_two()
                .clamp(MIN_PX, self.max_px.max(MIN_PX))
        });
        while self.fixed.is_none() && n < most && pack(charts, ks, 1.0, n, n.min(self.max_rows)).is_none() {
            n *= 2;
        }
        if self.by_texel {
            n = MIN_PX;
            while n < self.max_px && pack(charts, ks, 1.0, n, n.min(self.max_rows)).is_none() {
                n *= 2;
            }
        }
        let mut hi = 1.0f64;
        let mut tries = 0;
        while !self.by_texel && pack(charts, ks, hi, n, n.min(self.max_rows)).is_some() && tries < 64 {
            hi *= 2.0;
            tries += 1;
        }
        let mut lo = 0.0f64;
        for _ in 0..48 {
            let mid = 0.5 * (lo + hi);
            if pack(charts, ks, mid, n, n.min(self.max_rows)).is_some() {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        let lam = if self.by_texel && pack(charts, ks, 1.0, n, n.min(self.max_rows)).is_some() {
            1.0
        } else {
            lo
        };
        let at = pack(charts, ks, lam, n, n.min(self.max_rows)).unwrap_or_else(|| vec![(0, 0); charts.len()]);
        let rows = if self.by_texel {
            // the raster drops its empty rows
            let used = (charts.iter().zip(ks).zip(&at))
                .map(|((c, k), &(_, y))| f64::from(y + MARGIN) + (c.hi[1] - c.lo[1]) * (k[1] * lam))
                .fold(0.0f64, f64::max)
                .ceil() as u32
                + MARGIN;
            used.next_power_of_two().clamp(MARGIN * 4, n)
        } else {
            n
        };
        Fit { n, rows, lam, at }
    }
}

/// One shelf placement of every chart at the scale `lam`, or `None` when the
/// charts do not fit in `n` columns and `rows` rows. `ks` is the texel density along the axes of
/// each chart, in texels per metre. Returns the texel origin of each chart.
fn pack(charts: &[&Chart], ks: &[[f64; 2]], lam: f64, n: u32, rows: u32) -> Option<Vec<(u32, u32)>> {
    let m = 2 * MARGIN;
    let dims: Vec<(u32, u32)> = charts
        .iter()
        .zip(ks)
        .map(|(c, k)| {
            let w = ((c.hi[0] - c.lo[0]) * (k[0] * lam)).ceil().max(1.0);
            let h = ((c.hi[1] - c.lo[1]) * (k[1] * lam)).ceil().max(1.0);
            if w > f64::from(n) || h > f64::from(rows) {
                (n + 1, n + 1)
            } else {
                (w as u32 + m, h as u32 + m)
            }
        })
        .collect();
    let mut order: Vec<usize> = (0..charts.len()).collect();
    order.sort_by(|&a, &b| dims[b].1.cmp(&dims[a].1).then(a.cmp(&b)));
    let mut at = vec![(0u32, 0u32); charts.len()];
    let (mut x, mut y, mut shelf) = (0u32, 0u32, 0u32);
    for i in order {
        let (w, h) = dims[i];
        if w > n {
            return None;
        }
        if x + w > n {
            y += shelf;
            x = 0;
            shelf = 0;
        }
        at[i] = (x, y);
        x += w;
        shelf = shelf.max(h);
    }
    (y + shelf <= rows).then_some(at)
}

impl Unwrap {
    /// The groups and the charts of `tris`, in a fixed order (steps 1 to 3 of the module).
    pub fn new(tris: &[Tri]) -> Unwrap {
        let mut groups: BTreeMap<(usize, u8, bool), Vec<usize>> = BTreeMap::new();
        for (i, t) in tris.iter().enumerate() {
            let (axis, pos) = group_of(t);
            groups.entry((t.part, axis, pos)).or_default().push(i);
        }
        let mut flat: Vec<[[f64; 2]; 3]> = vec![[[0.0; 2]; 3]; tris.len()];
        let mut folds = 0usize;
        let groups = (groups.into_iter())
            .map(|((part, axis, _), list)| {
                let mut ids = Chart::empty();
                for &i in &list {
                    flat[i] = tris[i].pos.map(|p| project(p, axis));
                    ids.add(i, &flat[i]);
                }
                let ext = (ids.hi[0] - ids.lo[0]).max(ids.hi[1] - ids.lo[1]).max(1e-12);
                let made = (0..(CLEAR.len() + 1) * (GAPS.len() + 1)).map(|_| OnceLock::new()).collect();
                let g = Group { part, axis, ext, ids, own: surfaces(tris, &list), made };
                let (charts, f) = g.open(&flat, None);
                folds += f;
                let _ = g.made[0].set(charts);
                g
            })
            .collect();
        Unwrap { flat, groups, folds }
    }
}

impl Atlas {
    /// Lay out `tris`. `density[p]` is the texel density (texels per metre)
    /// that part `p` asks for. `fixed` sets the atlas size; else the size is
    /// the power of two that holds every chart at its density, between
    /// [`MIN_PX`] and `max_px`.
    pub fn layout(tris: &[Tri], density: &[f64], fixed: Option<u32>, max_px: u32) -> Atlas {
        Atlas::layout_sketch(&Unwrap::new(tris), density, fixed, max_px).fill()
    }

    /// [`Atlas::layout`] without the coverage (see [`Atlas::sketch`]).
    pub fn layout_sketch(
        charts: &Unwrap,
        density: &[f64],
        fixed: Option<u32>,
        max_px: u32,
    ) -> Atlas {
        let square: Vec<[f64; 3]> = density.iter().map(|&d| [d; 3]).collect();
        Atlas::build(charts, &square, fixed, max_px, u32::MAX, false)
    }

    /// Lay out `tris` for a texel LENGTH. `density[p]` is the density part `p`
    /// asks for along each texture-space axis, in texels per metre. A directional pattern varies along `X`
    /// ([`texbake::sample3`]), so a brushed grain needs fine texels on one axis
    /// only, and the raster holds it without the cost of a fine square.
    ///
    /// The size is the smallest power of two that holds every chart at its
    /// density, up to `max_px` columns and `max_rows` rows; at the cap, [`Atlas::scale`] says how much
    /// coarser the texels are. The raster drops its empty rows, and a bake takes
    /// 4 sub-samples along `u`, the axis of the fine grain, and 2 along `v`.
    pub fn layout_texel(
        tris: &[Tri],
        density: &[[f64; 3]],
        max_px: u32,
        max_rows: u32,
    ) -> Atlas {
        Atlas::sketch(&Unwrap::new(tris), density, max_px, max_rows).fill()
    }

    /// [`Atlas::layout_texel`] without the coverage: enough to measure a size, and cheap.
    /// [`Atlas::fill`] makes it ready for a bake.
    pub fn sketch(charts: &Unwrap, density: &[[f64; 3]], max_px: u32, max_rows: u32) -> Atlas {
        Atlas::build(charts, density, None, max_px, max_rows, true)
    }

    /// The largest layout of at most `px × rows` texels, as a sketch. `density[p]` is the
    /// density of part `p` in the smaller raster and `axes[p]` the need of its patterns. Every
    /// texel shrinks by the same factor, [`Atlas::scale`], so each face gains. An axis with no
    /// pattern (`axes` is 0) gives its room away.
    ///
    /// The room does not follow the need of each axis. A `scale:` pattern repeats over the
    /// thickness of a plate too, so its need on the thin sides is a hundred times that on the
    /// top, and the thin sides took the whole of a larger raster.
    pub fn grown(
        charts: &Unwrap,
        axes: &[[f64; 3]],
        density: &[f64],
        px: u32,
        rows: u32,
    ) -> Atlas {
        // The layout only scales down, so ask for more than any raster holds.
        const FULL: f64 = 1e4;
        let ask: Vec<[f64; 3]> = axes
            .iter()
            .zip(density)
            .map(|(k, d)| k.map(|k| if k > 0.0 { FULL * d } else { 0.0 }))
            .collect();
        let mut out = Atlas::sketch(charts, &ask, px, rows);
        out.scale *= FULL;
        out
    }

    fn build(
        unwrap: &Unwrap,
        density: &[[f64; 3]],
        fixed: Option<u32>,
        max_px: u32,
        max_rows: u32,
        by_texel: bool,
    ) -> Atlas {
        let Unwrap { flat, groups, folds } = unwrap;
        let of: Vec<[f64; 2]> = groups
            .iter()
            .map(|c| {
                let [x, y, z] = density[c.part];
                // the axes that `project` keeps
                let k = match c.axis {
                    0 => [y, z],
                    1 => [x, z],
                    _ => [x, y],
                };
                if by_texel {
                    chart_density(k, 8.0 / c.ext)
                } else {
                    k
                }
            })
            .collect();
        let charts_at = |level: &[usize], cut: usize| -> (Vec<&Chart>, Vec<[f64; 2]>) {
            (groups.iter().zip(level).zip(&of))
                .flat_map(|((g, &l), &k)| g.charts(flat, l, cut).iter().map(move |c| (c, k)))
                .unzip()
        };

        // 4. the size and the scale: of the charts as they are, with the surfaces apart that lie closer than
        // their margins at that scale, and of the far pieces.
        let size = Sizing { fixed, max_px, max_rows, by_texel };
        let mut level = vec![0; groups.len()];
        let (mut charts, mut ks) = charts_at(&level, 0);
        let mut fit = size.fit(&charts, &ks, 0);
        let apart: Vec<usize> =
            groups.iter().zip(&of).map(|(g, k)| g.level(k[0].min(k[1]) * fit.lam)).collect();
        let next = charts_at(&apart, 0);
        if next.0.len() > charts.len() && next.0.len() <= MAX_CHARTS {
            (charts, ks) = next;
            level = apart;
            fit = size.fit(&charts, &ks, 0);
        }
        for cut in 1..=GAPS.len() {
            let pieces = charts_at(&level, cut);
            if pieces.0.len() > charts.len() && pieces.0.len() <= MAX_CHARTS {
                let next = size.fit(&pieces.0, &pieces.1, fit.n);
                if next.better_than(&fit) {
                    ((charts, ks), fit) = (pieces, next);
                }
            }
        }
        let Fit { n, rows, lam, at } = fit;

        // 5. the corner coordinates and the coverage.
        let mut corner_px: Vec<[[f64; 2]; 3]> = vec![[[0.0; 2]; 3]; flat.len()];
        let mut texel = vec![[0.0; 2]; flat.len()];
        for ((c, k), &(ox, oy)) in charts.iter().zip(&ks).zip(&at) {
            let k = [k[0] * lam, k[1] * lam];
            for &i in &c.tris {
                texel[i] = k.map(|k| 1.0 / k.max(1e-12));
                for kk in 0..3 {
                    let q = flat[i][kk];
                    corner_px[i][kk] = [
                        f64::from(ox + MARGIN) + (q[0] - c.lo[0]) * k[0],
                        f64::from(oy + MARGIN) + (q[1] - c.lo[1]) * k[1],
                    ];
                }
            }
        }
        let corner_uv = corner_px
            .iter()
            .map(|t| t.map(|c| [c[0] / f64::from(n), c[1] / f64::from(rows)]))
            .collect();
        Atlas {
            size: n,
            rows,
            subsamples: if by_texel {
                [4, 2]
            } else {
                [SUBSAMPLES; 2]
            },
            corner_uv,
            charts: charts.len(),
            scale: lam,
            pattern_held: 1.0,
            spread: false,
            folds: *folds,
            texel,
            cover: Vec::new(),
        }
    }

    /// Fill the texels that no triangle covers.
    fn rest(&self, v: &mut [[f64; 3]], set: &mut [bool]) {
        let (n, rows) = (self.size as usize, self.rows as usize);
        if self.spread {
            spread(v, set, n, rows);
        } else {
            dilate(v, set, n, rows);
        }
    }

    /// Find the triangle under each texel, which a bake needs. It is 4 bytes for each texel,
    /// so a caller that holds many layouts fills each one when it bakes it.
    pub fn fill(mut self) -> Atlas {
        let (n, rows) = (self.size, self.rows);
        let nn = n as usize;
        let mut cover = vec![NONE; nn * rows as usize];
        for i in 0..self.corner_uv.len() {
            let t = &self.corner_px(i);
            let a = area2(t);
            if a.abs() <= 1e-18 {
                continue;
            }
            let (mut x0, mut y0, mut x1, mut y1) = (
                f64::INFINITY,
                f64::INFINITY,
                f64::NEG_INFINITY,
                f64::NEG_INFINITY,
            );
            for c in t {
                x0 = x0.min(c[0]);
                y0 = y0.min(c[1]);
                x1 = x1.max(c[0]);
                y1 = y1.max(c[1]);
            }
            let i0 = ((x0 - 0.5).floor().max(0.0)) as usize;
            let j0 = ((y0 - 0.5).floor().max(0.0)) as usize;
            let i1 = ((x1 - 0.5).ceil().min(f64::from(n - 1))) as usize;
            let j1 = ((y1 - 0.5).ceil().min(f64::from(rows - 1))) as usize;
            for j in j0..=j1 {
                // Texel `ii` has its centre at `ii + 0.5`; one texel more on each side.
                let (lo, hi) = row_span(t, a, j as f64 + 0.5);
                let r0 = i0.max((lo - 1.5).floor().max(0.0) as usize);
                let r1 = i1.min((hi + 0.5).ceil().max(0.0) as usize);
                for ii in r0..=r1 {
                    let p = [ii as f64 + 0.5, j as f64 + 0.5];
                    let l = bary(t, a, p);
                    if l.iter().all(|&v| v >= -1e-9) && cover[j * nn + ii] == NONE {
                        cover[j * nn + ii] = i as u32;
                    }
                }
            }
        }
        self.skirt(&mut cover);
        self.cover = cover;
        self
    }

    /// Give the [`MARGIN`] texels round each chart the triangle beside them. The bake reads the
    /// field in the plane of that triangle, past its edge, so a filtered read at the edge of a
    /// chart mixes two values of the field.
    fn skirt(&self, cover: &mut [u32]) {
        let (n, rows) = (self.size as usize, self.rows as usize);
        let mut edge: Vec<usize> = (0..cover.len()).filter(|&k| cover[k] == NONE).collect();
        for _ in 0..MARGIN {
            let mut add: Vec<(usize, u32)> = Vec::new();
            edge.retain(|&k| {
                let (i, j) = (k % n, k / n);
                let p = [i as f64 + 0.5, j as f64 + 0.5];
                let mut best = (f64::NEG_INFINITY, NONE);
                for y in j.saturating_sub(1)..=(j + 1).min(rows - 1) {
                    for x in i.saturating_sub(1)..=(i + 1).min(n - 1) {
                        let t = cover[y * n + x];
                        if t == NONE || t == best.1 {
                            continue;
                        }
                        // the triangle that `p` is the least outside of, in texels
                        let c = self.corner_px(t as usize);
                        let a = area2(&c);
                        let l = bary(&c, a, p);
                        // no `hypot`: it is another function in the browser
                        let side = |q: [f64; 2], r: [f64; 2]| {
                            let d = [q[0] - r[0], q[1] - r[1]];
                            (d[0] * d[0] + d[1] * d[1]).sqrt().max(1e-9)
                        };
                        let long = [side(c[1], c[2]), side(c[2], c[0]), side(c[0], c[1])];
                        let out = (0..3)
                            .map(|k| l[k] * (a.abs() / long[k]))
                            .fold(f64::INFINITY, f64::min);
                        if out > best.0 {
                            best = (out, t);
                        }
                    }
                }
                if best.1 != NONE {
                    add.push((k, best.1));
                }
                best.1 == NONE
            });
            for (k, t) in add {
                cover[k] = t;
            }
        }
    }

    /// The pixel corners of triangle `i`.
    fn corner_px(&self, i: usize) -> [[f64; 2]; 3] {
        let (n, m) = (f64::from(self.size), f64::from(self.rows));
        self.corner_uv[i].map(|c| [c[0] * n, c[1] * m])
    }

    /// Bake one field over the atlas: `f(tri, p_tex, uv)` at each texel's own
    /// surface point. The result is LINEAR, one triple per texel, dilated.
    pub fn bake_linear(
        &self,
        tris: &[Tri],
        f: impl Fn(&Tri, [f64; 3], [f64; 2]) -> [f64; 3] + Sync,
    ) -> Vec<[f64; 3]> {
        let n = self.size as usize;
        let rows = self.rows as usize;
        let [su, sv] = self.subsamples;
        let mut out = vec![[0.0f64; 3]; n * rows];
        let mut set = vec![false; n * rows];
        each_row(&mut out, &mut set, n, |j, out, set| {
            let mut cache: Option<(usize, [[f64; 2]; 3], f64)> = None;
            for i in 0..n {
                let t = self.cover[j * n + i];
                if t == NONE {
                    continue;
                }
                let t = t as usize;
                let (px, a) = match cache {
                    Some((k, px, a)) if k == t => (px, a),
                    _ => {
                        let px = self.corner_px(t);
                        let a = area2(&px);
                        cache = Some((t, px, a));
                        (px, a)
                    }
                };
                let tri = &tris[t];
                let mut acc = [0.0f64; 3];
                for sj in 0..sv {
                    for si in 0..su {
                        let p = [
                            i as f64 + (si as f64 + 0.5) / su as f64,
                            j as f64 + (sj as f64 + 0.5) / sv as f64,
                        ];
                        let l = bary(&px, a, p);
                        let c = f(tri, interp3(&tri.tex, l), interp2(&tri.uv, l));
                        for k in 0..3 {
                            acc[k] += c[k];
                        }
                    }
                }
                let w = (su * sv) as f64;
                out[i] = [acc[0] / w, acc[1] / w, acc[2] / w];
                set[i] = true;
            }
        });
        self.rest(&mut out, &mut set);
        out
    }

    /// The tangent-space NORMAL map of a height field `h(tri, p_tex, uv)` over
    /// the atlas: glTF RGB per texel. The tangent is `+u`; the bitangent is
    /// the direction of `−v` (up the image), as a glTF importer builds it.
    ///
    /// The slope is per METRE of the placed surface ([`texbake::BUMP_RELIEF_M`]):
    /// at each texel the two central differences of `h` run over a step of
    /// ½ texel each way, and each divides by the length in metres of that step
    /// in the placed frame (`Tri::pos`). So the slope depends on neither the
    /// atlas size nor the size of the part.
    pub fn bake_normal(
        &self,
        tris: &[Tri],
        h: impl Fn(&Tri, [f64; 3], [f64; 2]) -> f64,
    ) -> Image {
        let n = self.size as usize;
        let rows = self.rows as usize;
        let mut slope = vec![[0.0f64; 3]; n * rows];
        let mut set = vec![false; n * rows];
        for j in 0..rows {
            for i in 0..n {
                let t = self.cover[j * n + i];
                if t == NONE {
                    continue;
                }
                let t = t as usize;
                let tri = &tris[t];
                let px = self.corner_px(t);
                let a = area2(&px);
                let p = [i as f64 + 0.5, j as f64 + 0.5];
                let at = |q: [f64; 2]| {
                    let l = bary(&px, a, q);
                    (
                        interp3(&tri.tex, l),
                        interp2(&tri.uv, l),
                        interp3(&tri.pos, l),
                    )
                };
                let e = 0.5;
                let d = |dq: [f64; 2]| {
                    let (p1, u1, w1) = at([p[0] + dq[0], p[1] + dq[1]]);
                    let (p0, u0, w0) = at([p[0] - dq[0], p[1] - dq[1]]);
                    let dh = h(tri, p1, u1) - h(tri, p0, u0);
                    let mut len2 = 0.0;
                    for k in 0..3 {
                        len2 += (w1[k] - w0[k]) * (w1[k] - w0[k]);
                    }
                    if len2 > 1e-24 {
                        texbake::slope_of(dh, len2.sqrt())
                    } else {
                        0.0
                    }
                };
                let du = d([e, 0.0]);
                let dv_up = -d([0.0, e]);
                slope[j * n + i] = [du, dv_up, 0.0];
                set[j * n + i] = true;
            }
        }
        self.rest(&mut slope, &mut set);
        let mut rgb = Vec::with_capacity(n * rows * 3);
        for s in &slope {
            rgb.extend_from_slice(&texbake::normal_rgb(s[0], s[1]));
        }
        Image {
            w: self.size,
            h: self.rows,
            rgb,
        }
    }
}

/// The barycentric coordinates of `p` in the 2-D triangle `t` of signed
/// doubled area `a`.
pub(crate) fn bary(t: &[[f64; 2]; 3], a: f64, p: [f64; 2]) -> [f64; 3] {
    let e =
        |u: [f64; 2], v: [f64; 2]| (v[0] - u[0]) * (p[1] - u[1]) - (p[0] - u[0]) * (v[1] - u[1]);
    [e(t[1], t[2]) / a, e(t[2], t[0]) / a, e(t[0], t[1]) / a]
}

/// The x interval of the line `y` where each coordinate of [`bary`] is at least `-1e-9` in
/// the triangle `t` of signed doubled area `a`. The rounding error is below 0.01 texel in
/// an atlas of 4096 texels: an edge that is level to 1e-6 texel gives no bound here. The
/// caller widens the interval by one texel and tests each texel in it.
fn row_span(t: &[[f64; 2]; 3], a: f64, y: f64) -> (f64, f64) {
    let (mut lo, mut hi) = (f64::NEG_INFINITY, f64::INFINITY);
    for (u, v) in [(t[1], t[2]), (t[2], t[0]), (t[0], t[1])] {
        let rise = v[1] - u[1];
        if rise.abs() < 1e-6 {
            continue;
        }
        let x = u[0] + ((v[0] - u[0]) * (y - u[1]) + 1e-9 * a) / rise;
        if (rise > 0.0) == (a > 0.0) {
            hi = hi.min(x);
        } else {
            lo = lo.max(x);
        }
    }
    (lo, hi)
}

pub(crate) fn interp3(c: &[[f64; 3]; 3], l: [f64; 3]) -> [f64; 3] {
    [
        l[0] * c[0][0] + l[1] * c[1][0] + l[2] * c[2][0],
        l[0] * c[0][1] + l[1] * c[1][1] + l[2] * c[2][1],
        l[0] * c[0][2] + l[1] * c[1][2] + l[2] * c[2][2],
    ]
}

pub(crate) fn interp2(c: &[[f64; 2]; 3], l: [f64; 3]) -> [f64; 2] {
    [
        l[0] * c[0][0] + l[1] * c[1][0] + l[2] * c[2][0],
        l[0] * c[0][1] + l[1] * c[1][1] + l[2] * c[2][1],
    ]
}

/// Call `f(j, block)` for each block `j` of `size` values. A block reads no other block, so the
/// native build shares them between the cores, and the result is the same as in one thread.
pub(crate) fn each_block<T: Send>(out: &mut [T], size: usize, f: impl Fn(usize, &mut [T]) + Sync) {
    #[cfg(not(target_arch = "wasm32"))]
    {
        let cores = std::thread::available_parallelism().map_or(1, |c| c.get());
        let queue = std::sync::Mutex::new(out.chunks_mut(size).enumerate());
        std::thread::scope(|scope| {
            for _ in 0..cores {
                scope.spawn(|| loop {
                    let job = queue.lock().map(|mut q| q.next());
                    let Ok(Some((j, block))) = job else { break };
                    f(j, block);
                });
            }
        });
    }
    #[cfg(target_arch = "wasm32")]
    for (j, block) in out.chunks_mut(size).enumerate() {
        f(j, block);
    }
}

/// Call `f(row, values, coverage)` for each row of `n` texels. A row reads no other
/// row, so the native build shares them between the cores, and the result is the
/// same as in one thread.
fn each_row(
    out: &mut [[f64; 3]],
    set: &mut [bool],
    n: usize,
    f: impl Fn(usize, &mut [[f64; 3]], &mut [bool]) + Sync,
) {
    #[cfg(not(target_arch = "wasm32"))]
    {
        let cores = std::thread::available_parallelism().map_or(1, |c| c.get());
        let jobs: Vec<_> = out
            .chunks_mut(n)
            .zip(set.chunks_mut(n))
            .enumerate()
            .collect();
        let queue = std::sync::Mutex::new(jobs.into_iter());
        std::thread::scope(|scope| {
            for _ in 0..cores {
                scope.spawn(|| loop {
                    let job = queue.lock().map(|mut q| q.next());
                    let Ok(Some((j, (o, s)))) = job else { break };
                    f(j, o, s);
                });
            }
        });
    }
    #[cfg(target_arch = "wasm32")]
    for (j, (o, s)) in out.chunks_mut(n).zip(set.chunks_mut(n)).enumerate() {
        f(j, o, s);
    }
}

/// Fill the texels that are not set from the set ones near them: each coarser level holds the mean
/// of the set texels of a 2 × 2 block, and an empty texel takes the finest level that has a value.
/// So a mip near the edge of a chart reads that chart.
fn spread(v: &mut [[f64; 3]], set: &[bool], n: usize, rows: usize) {
    let mut levels = vec![(n, rows, v.to_vec(), set.to_vec())];
    while let Some((n, rows, v, set)) = levels.last().filter(|l| l.0 * l.1 > 1) {
        let (w, h) = (n.div_ceil(2), rows.div_ceil(2));
        let (mut up, mut has) = (vec![[0.0; 3]; w * h], vec![0.0f64; w * h]);
        for j in 0..*rows {
            for i in 0..*n {
                let (k, to) = (j * n + i, j / 2 * w + i / 2);
                if set[k] {
                    (0..3).for_each(|c| up[to][c] += v[k][c]);
                    has[to] += 1.0;
                }
            }
        }
        for (c, w) in up.iter_mut().zip(&has).filter(|(_, w)| **w > 0.0) {
            *c = c.map(|c| c / w);
        }
        let has = has.iter().map(|w| *w > 0.0).collect();
        levels.push((w, h, up, has));
    }
    for j in 0..rows {
        for i in 0..n {
            if set[j * n + i] {
                continue;
            }
            let near = levels.iter().enumerate().skip(1).find_map(|(l, (w, _, v, set))| {
                let k = (j >> l) * w + (i >> l);
                set[k].then(|| v[k])
            });
            v[j * n + i] = near.unwrap_or([0.0; 3]);
        }
    }
}

/// Fill the texels no triangle covers: [`MARGIN`] rings of the mean of their
/// set 8-neighbours, then the mean of every set texel.
fn dilate(v: &mut [[f64; 3]], set: &mut [bool], n: usize, rows: usize) {
    // The texels that a ring can fill: the unset neighbours of the ring before it.
    let near = |k: usize, set: &[bool], out: &mut Vec<usize>| {
        let (i, j) = (k % n, k / n);
        for y in j.saturating_sub(1)..=(j + 1).min(rows - 1) {
            for x in i.saturating_sub(1)..=(i + 1).min(n - 1) {
                if !set[y * n + x] {
                    out.push(y * n + x);
                }
            }
        }
    };
    let mut ring: Vec<usize> = Vec::new();
    for k in (0..n * rows).filter(|&k| set[k]) {
        near(k, set, &mut ring);
    }
    for _ in 0..MARGIN {
        ring.sort_unstable();
        ring.dedup();
        let mut add: Vec<(usize, [f64; 3])> = Vec::with_capacity(ring.len());
        for &at in &ring {
            let (i, j) = (at % n, at / n);
            let mut acc = [0.0; 3];
            let mut w = 0.0;
            for dj in -1i64..=1 {
                for di in -1i64..=1 {
                    let (x, y) = (i as i64 + di, j as i64 + dj);
                    if x < 0 || y < 0 || x >= n as i64 || y >= rows as i64 {
                        continue;
                    }
                    let k = y as usize * n + x as usize;
                    if set[k] {
                        for c in 0..3 {
                            acc[c] += v[k][c];
                        }
                        w += 1.0;
                    }
                }
            }
            if w > 0.0 {
                add.push((at, [acc[0] / w, acc[1] / w, acc[2] / w]));
            }
        }
        if add.is_empty() {
            break;
        }
        for &(k, c) in &add {
            v[k] = c;
            set[k] = true;
        }
        ring.clear();
        for (k, _) in add {
            near(k, set, &mut ring);
        }
    }
    let (mut acc, mut w) = ([0.0; 3], 0.0);
    for (k, s) in set.iter().enumerate() {
        if *s {
            for c in 0..3 {
                acc[c] += v[k][c];
            }
            w += 1.0;
        }
    }
    let mean = if w > 0.0 {
        [acc[0] / w, acc[1] / w, acc[2] / w]
    } else {
        [0.0; 3]
    };
    for (k, s) in set.iter().enumerate() {
        if !*s {
            v[k] = mean;
        }
    }
}

/// A linear raster as an 8-bit [`Image`]: sRGB for a colour slot, linear for
/// a data slot. `size` is the number of columns.
pub fn encode(lin: &[[f64; 3]], size: u32, color: bool) -> Image {
    let mut rgb = Vec::with_capacity(lin.len() * 3);
    let byte = |v: f64| {
        if color {
            texbake::srgb(v)
        } else {
            (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8
        }
    };
    // Most texels repeat the one before: the background, and each flat colour.
    let mut last = ([f64::NAN; 3], [0u8; 3]);
    for c in lin {
        if *c != last.0 {
            last = (*c, c.map(byte));
        }
        rgb.extend_from_slice(&last.1);
    }
    Image {
        w: size,
        h: lin.len() as u32 / size,
        rgb,
    }
}

/// An atlas is COARSE when [`Atlas::pattern_held`] is below this: fewer than 4 of the 12
/// texels that show one repeat of a smooth pattern. Below 2 the repeat is not there.
pub const COARSE: f64 = 1.0 / 3.0;

/// The texels that [`density`] asks for in one repeat of a pattern.
fn texels_per_repeat(kind: texbake::Kind) -> f64 {
    match kind {
        texbake::Kind::Noise | texbake::Kind::Wave | texbake::Kind::Rings => 48.0,
        texbake::Kind::Grid | texbake::Kind::Dots | texbake::Kind::Voronoi => 40.0,
        _ => 28.0,
    }
}

/// The texel density (texels per metre) a tree asks for on a part whose
/// texture-space bounding box has span `span`: the largest of each leaf's
/// [`texbake::auto_resolution`] spread over one repeat, and at least
/// [`MIN_PX`] over the part's longest axis. An image leaf asks for its width
/// over the part's shortest axis (one image per region).
pub fn density(node: &texbake::TexNode, span: [f64; 3]) -> f64 {
    let pos: Vec<f64> = span.iter().copied().filter(|s| *s > 1e-12).collect();
    let longest = pos.iter().copied().fold(0.0f64, f64::max).max(1e-6);
    let shortest = pos.iter().copied().fold(f64::INFINITY, f64::min);
    let shortest = if shortest.is_finite() {
        shortest
    } else {
        longest
    };
    let mut d = f64::from(MIN_PX) / longest;
    walk(node, &mut |n| match n {
        texbake::TexNode::Leaf(spec) => {
            let per = texels_per_repeat(spec.kind);
            let repeat = if spec.metric {
                1.0 / spec.scale.max(1e-12)
            } else {
                shortest / spec.scale.max(1e-12)
            };
            d = d.max(per / (repeat * spec.stretch.min(1.0)).max(1e-9));
        }
        texbake::TexNode::Image(g, _) => {
            d = d.max(f64::from(g.w.max(g.h)) / shortest.max(1e-9));
        }
        _ => {}
    });
    d
}

/// The densities (texels per metre) for texels of the length `texel`, on each axis along
/// which the tree changes ([`texbake::TexSpec::rates`]).
pub fn density_texel(node: &texbake::TexNode, span: [f64; 3], texel: f64) -> [f64; 3] {
    axes_of(node, span, |_| 1.0).map(|k| if k > 0.0 { 1.0 / texel } else { 0.0 })
}

/// The share of [`density`] that an automatic raster must hold for one leaf: 12 of the
/// 48 texels of a repeat for a smooth pattern ([`texbake::AUTO_HOLD`]), and twice
/// that share for one with hard edges ([`texbake::EDGE_HOLD`]), because a coarse texel blurs an edge that a viewer sees.
pub fn hold(node: &texbake::TexNode) -> f64 {
    use texbake::Kind::{Checker, Dots, Grid};
    match node {
        texbake::TexNode::Leaf(s) if matches!(s.kind, Checker | Dots | Grid) => texbake::EDGE_HOLD,
        _ => texbake::AUTO_HOLD,
    }
}

/// The texels per metre that hold a tree along each texture-space axis, 0 on an axis with
/// no pattern: the share [`hold`] of the density of each leaf, at the rate that the leaf
/// changes along the axis ([`texbake::TexSpec::rates`]).
pub fn density_axes(node: &texbake::TexNode, span: [f64; 3]) -> [f64; 3] {
    axes_of(node, span, hold)
}

/// The texels per metre that hold the share `share` of each leaf, by axis.
fn axes_of(
    node: &texbake::TexNode,
    span: [f64; 3],
    share: impl Fn(&texbake::TexNode) -> f64,
) -> [f64; 3] {
    let mut out = [0.0f64; 3];
    walk(node, &mut |n| match n {
        texbake::TexNode::Leaf(s) => {
            for (k, rate) in s.rates().into_iter().enumerate().filter(|(_, r)| *r > 0.0) {
                // a `scale:` leaf repeats over the box of the part, on each axis by its
                // own side, and a flat sheet has no pattern on the axis with no extent
                let side = if s.metric { 1.0 } else { span[k] };
                if side > 1e-9 {
                    let d = texels_per_repeat(s.kind) * s.scale * rate / side;
                    out[k] = out[k].max(d * share(n));
                }
            }
        }
        texbake::TexNode::Image(..) => {
            let d = density(n, span) * share(n);
            out = out.map(|k| k.max(d));
        }
        _ => {}
    });
    out
}

fn walk(n: &texbake::TexNode, f: &mut impl FnMut(&texbake::TexNode)) {
    f(n);
    for c in n.children() {
        walk(c, f);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn quad(part: usize, o: [f64; 3], u: [f64; 3], v: [f64; 3]) -> Vec<Tri> {
        let p = |a: f64, b: f64| {
            [
                o[0] + a * u[0] + b * v[0],
                o[1] + a * u[1] + b * v[1],
                o[2] + a * u[2] + b * v[2],
            ]
        };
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

    #[test]
    fn opposite_faces_take_different_charts_and_no_texel_is_shared() {
        // the +Z and the −Z face of a unit cube project on one square.
        let mut tris = quad(0, [0.0, 0.0, 1.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]);
        tris.extend(quad(0, [0.0, 0.0, 0.0], [0.0, 1.0, 0.0], [1.0, 0.0, 0.0]));
        let at = Atlas::layout(&tris, &[64.0], None, 1024);
        assert_eq!(at.charts, 2, "+Z and -Z are two groups");
        assert_eq!(at.folds, 0);
        let top: Vec<f64> = at.corner_uv[..2].iter().flatten().map(|c| c[0]).collect();
        let bot: Vec<f64> = at.corner_uv[2..].iter().flatten().map(|c| c[0]).collect();
        let (tmax, bmin) = (
            top.iter().copied().fold(f64::MIN, f64::max),
            bot.iter().copied().fold(f64::MAX, f64::min),
        );
        let (bmax, tmin) = (
            bot.iter().copied().fold(f64::MIN, f64::max),
            top.iter().copied().fold(f64::MAX, f64::min),
        );
        assert!(tmax <= bmin || bmax <= tmin, "the two charts sit apart");
    }

    /// The raster skips the texels outside [`row_span`]. No texel that [`bary`] accepts may
    /// be one of them, for a sliver and for a level edge too.
    #[test]
    fn the_row_span_holds_each_texel_of_the_triangle() {
        let mut seed = 7u64;
        let mut unit = || {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
            (seed >> 11) as f64 / (1u64 << 53) as f64
        };
        let mut held = 0;
        for case in 0..4000 {
            let mut t = [[0.0; 2]; 3].map(|_: [f64; 2]| [unit() * 64.0, unit() * 64.0]);
            match case % 4 {
                1 => t[2] = [t[0][0] + 1e-7 * unit(), t[0][1] + 1e-3 * unit()],
                2 => t[1][1] = t[0][1] + 1e-7 * (unit() - 0.5),
                3 => t[1][1] = t[0][1],
                _ => {}
            }
            let a = area2(&t);
            if a.abs() <= 1e-18 {
                continue;
            }
            for j in 0..64 {
                let y = f64::from(j) + 0.5;
                let (lo, hi) = row_span(&t, a, y);
                for i in 0..64 {
                    let x = f64::from(i) + 0.5;
                    if bary(&t, a, [x, y]).iter().all(|&v| v >= -1e-9) {
                        assert!(
                            lo - 1.0 < x && x < hi + 1.0,
                            "case {case}: {t:?} at {x}, {y}"
                        );
                        held += 1;
                    }
                }
            }
        }
        assert!(held > 100_000, "{held}");
    }

    /// AF-259: two far pieces of one part need no room for the empty space between them, and a
    /// face that holds together stays one chart.
    #[test]
    fn far_pieces_of_a_part_are_charts_of_their_own() {
        let quad = |part, at: [f64; 2], w: f64, h: f64| {
            quad(part, [at[0], at[1], 0.0], [w, 0.0, 0.0], [0.0, h, 0.0])
        };
        let board = |part, x| quad(part, [x, 0.0], 0.012, 0.45);
        let one: Vec<Tri> = [board(0, 0.0), board(0, 0.77)].concat();
        let two: Vec<Tri> = [board(0, 0.0), board(1, 0.77)].concat();
        let (a, b) = (
            Atlas::layout(&one, &[4000.0], Some(1024), 4096),
            Atlas::layout(&two, &[4000.0; 2], Some(1024), 4096),
        );
        assert_eq!((a.charts, a.folds, a.scale), (2, 0, b.scale));
        // the boards are 1800 texels long, and one chart of both took 4096
        let a = Atlas::layout(&one, &[4000.0], None, 4096);
        assert_eq!((a.size, a.charts), (2048, 2));
        assert!(a.scale >= 1.0, "{}", a.scale);
        let (a, b) = (
            Atlas::layout_texel(&one, &[[5000.0; 3]], 2048, 2048),
            Atlas::layout_texel(&two, &[[5000.0; 3]; 2], 2048, 2048),
        );
        assert_eq!((a.size, a.rows, a.charts, a.scale), (b.size, b.rows, 2, b.scale));

        // a cross of four boards round a hole: a strip along each axis meets a board
        let ring = [
            quad(0, [0.0, 0.0], 0.8, 0.1),
            quad(0, [0.9, 0.0], 0.1, 0.8),
            quad(0, [0.2, 0.9], 0.8, 0.1),
            quad(0, [0.0, 0.2], 0.1, 0.8),
        ]
        .concat();
        assert_eq!(Atlas::layout(&ring, &[100.0], Some(256), 1024).charts, 1);
        // two halves of one face, cut in triangles that share no corner: no cut, so no seam
        let face = [quad(0, [0.0, 0.0], 0.5, 1.0), quad(0, [0.5, 0.0], 0.5, 1.0)].concat();
        assert_eq!(Atlas::layout(&face, &[100.0], Some(256), 1024).charts, 1);
    }

    /// Two surfaces that lie side by side in the plane and that do not touch keep their margins, or a
    /// filter reads one in the other. A connected surface stays one chart.
    #[test]
    fn surfaces_that_do_not_touch_keep_their_margins() {
        let quad = |x: f64, z: f64, lean: f64| quad(0, [x, 0.0, z], [0.5, 0.0, lean], [0.0, 1.0, 0.0]);
        let gap = |a: &Atlas| {
            let xs = |r: std::ops::Range<usize>| {
                let v: Vec<f64> = a.corner_uv[r].iter().flatten().map(|c| c[0] * f64::from(a.size)).collect();
                (v.iter().copied().fold(f64::INFINITY, f64::min), v.iter().copied().fold(0.0, f64::max))
            };
            let (p, q) = (xs(0..2), xs(2..4));
            (q.0 - p.1).max(p.0 - q.1)
        };
        // a step: the two floors share a line in the plane
        let step = [quad(0.0, 0.0, 0.0), quad(0.5, 0.2, 0.0)].concat();
        for size in [256, 64] {
            let a = Atlas::layout(&step, &[100.0], Some(size), 1024);
            assert_eq!((a.charts, a.folds), (2, 0));
            assert!(gap(&a) >= APART - 1.0, "{size}: {}", gap(&a));
        }
        // the lower floor leans up to the upper one: one surface
        let ramp = [quad(0.0, 0.0, 0.2), quad(0.5, 0.2, 0.0)].concat();
        assert_eq!(Atlas::layout(&ramp, &[100.0], Some(256), 1024).charts, 1);
        // 3 texels between the floors are too few, and 40 are enough
        for (space, charts) in [(0.03, 2), (0.4, 1)] {
            let far = Unwrap::new(&[quad(0.0, 0.0, 0.0), quad(0.5 + space, 0.2, 0.0)].concat());
            let g = &far.groups[0];
            assert_eq!(g.charts(&far.flat, g.level(100.0), 0).len(), charts, "{space}");
        }
    }

    #[test]
    fn a_fold_opens_a_new_chart() {
        // two +Z faces of one part, one above the other: a `U` profile's floors.
        let mut tris = quad(0, [0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]);
        tris.extend(quad(0, [0.2, 0.2, 0.5], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]));
        let at = Atlas::layout(&tris, &[64.0], None, 1024);
        assert_eq!(at.charts, 2);
        assert_eq!(at.folds, 1, "the upper floor overlaps the lower one");
        // every texel belongs to at most one triangle, by construction; the
        // two floors cover disjoint texels.
        let mut seen = std::collections::HashSet::new();
        for &c in &at.cover {
            if c != NONE {
                seen.insert(c);
            }
        }
        assert_eq!(seen.len(), 4, "all four triangles own texels");
    }

    #[test]
    fn a_bake_holds_the_field_at_the_point_that_samples_it() {
        let tris = quad(0, [0.0, 0.0, 0.0], [2.0, 0.0, 0.0], [0.0, 1.0, 0.0]);
        let at = Atlas::layout(&tris, &[100.0], Some(256), 1024);
        let lin = at.bake_linear(&tris, |_, p, _| [p[0], p[1], 0.0]);
        // the texel under the first corner of the first triangle (0, 0, 0)
        // holds about (0, 0); the one under the far corner holds about (2, 1).
        let n = at.size as usize;
        let read = |uv: [f64; 2]| {
            let (i, j) = ((uv[0] * n as f64) as usize, (uv[1] * n as f64) as usize);
            lin[j.min(n - 1) * n + i.min(n - 1)]
        };
        let a = read(at.corner_uv[0][0]);
        let c = read(at.corner_uv[0][2]);
        assert!(a[0] < 0.05 && a[1] < 0.05, "{a:?}");
        assert!(
            (c[0] - 2.0).abs() < 0.05 && (c[1] - 1.0).abs() < 0.05,
            "{c:?}"
        );
    }

    #[test]
    fn the_margin_of_a_chart_holds_the_field_past_the_edge() {
        // a hard line along X that goes over the edge of the chart (AF-476)
        let tris = quad(0, [0.0; 3], [2.0, 0.0, 0.0], [0.0, 1.0, 0.0]);
        let at = Atlas::layout(&tris, &[100.0], Some(256), 1024);
        let lin = at.bake_linear(&tris, |_, p, _| [p[0], p[1], f64::from(p[0] > 1.0)]);
        let n = at.size as usize;
        let [a, b, c] = at.corner_uv[0].map(|c| c.map(|v| v * n as f64));
        let margin = f64::from(MARGIN);
        let mut seen = 0;
        for j in 0..n {
            for i in 0..n {
                let q = [i as f64 + 0.5, j as f64 + 0.5];
                let near = |k: usize| {
                    q[k] > a[k] - margin && q[k] < c[k] + margin && (q[k] < a[k] || q[k] > c[k])
                };
                let inside = |k: usize| q[k] > a[k] && q[k] < c[k];
                if !(near(0) && inside(1) || near(1) && inside(0)) {
                    continue;
                }
                seen += 1;
                let x = 2.0 * (q[0] - a[0]) / (b[0] - a[0]);
                let y = (q[1] - a[1]) / (c[1] - a[1]);
                let got = lin[j * n + i];
                assert!((got[0] - x).abs() < 1e-9 && (got[1] - y).abs() < 1e-9, "{got:?} at {x} {y}");
                if (x - 1.0).abs() > 0.02 {
                    assert_eq!(got[2], f64::from(x > 1.0), "the line at {x} {y}");
                }
            }
        }
        assert!(seen > 1000, "{seen} texels of the margin");
    }

    #[test]
    fn a_layout_by_texel_length_is_fine_on_the_grain_axis_only() {
        // A plate of 0.4 m by 0.3 m, with a brush line each 1 mm along X.
        let tris = quad(0, [0.0; 3], [0.4, 0.0, 0.0], [0.0, 0.3, 0.0]);
        let line = |x: f64| 0.5 + 0.5 * (std::f64::consts::TAU * x / 0.001).sin();
        let at = Atlas::layout_texel(&tris, &[[10_000.0, 0.0, 0.0]], 4096, 4096);
        assert!(at.scale >= 1.0, "the raster holds the density: {}", at.scale);
        assert!(at.rows < at.size, "{} rows of {}", at.rows, at.size);
        let lin = at.bake_linear(&tris, |_, p, _| [line(p[0]), p[1], 0.0]);
        assert_eq!(lin.len(), (at.size * at.rows) as usize);
        // Read the raster at points inside the first triangle, through its own UV.
        let [a, b, c] = at.corner_uv[0];
        for k in 1..40 {
            let (s, t) = (f64::from(k) / 41.0, 0.3 * f64::from(k) / 41.0);
            let (s, t) = (s - t, t);
            let uv = [0, 1].map(|i| a[i] + s * (b[i] - a[i]) + t * (c[i] - a[i]));
            let (i, j) = (uv[0] * f64::from(at.size), uv[1] * f64::from(at.rows));
            // the centre of the texel, back on the plate
            let x = 0.4 * (s + t) + 0.4 * (i.floor() + 0.5 - i) / f64::from(at.size) / (b[0] - a[0]);
            let got = lin[j as usize * at.size as usize + i as usize];
            assert!((got[0] - line(x)).abs() < 0.12, "x {x}: {} for {}", got[0], line(x));
            assert!((got[1] - 0.3 * t).abs() < 0.01, "y {}: {}", 0.3 * t, got[1]);
        }
        // The limit of the rows holds too, and it costs density.
        let low = Atlas::layout_texel(&tris, &[[10_000.0, 5_000.0, 5_000.0]], 4096, 1024);
        assert!(low.rows <= 1024 && low.scale < 1.0, "{} rows, {}", low.rows, low.scale);
        // A pattern on both axes gets square texels, or its mip levels blur.
        let both = Atlas::layout_texel(&tris, &[[2_000.0, 500.0, 500.0]], 4096, 4096);
        let texel = |at: &Atlas, i: usize, px: u32| {
            (at.corner_uv[0][1][i] - at.corner_uv[0][0][i]).abs().max(
                (at.corner_uv[0][2][i] - at.corner_uv[0][0][i]).abs()) * f64::from(px)
        };
        let (u, v) = (texel(&both, 0, both.size) / 0.4, texel(&both, 1, both.rows) / 0.3);
        assert!((u / v - 1.0).abs() < 0.01, "{u} and {v} texels per metre");
        // At the limit the layout says how much longer the texel is.
        assert!(Atlas::layout_texel(&tris, &[[10_000.0, 0.0, 0.0]], 1024, 1024).scale < 0.5);
    }

    #[test]
    fn a_thin_part_asks_for_fine_texels_on_its_thin_side_only() {
        // `scale: 5` on a table top of 1.5 × 0.6 × 0.06 m: 5 cells on each axis of the box
        let def = serde_json::json!({"pattern": "noise", "scale": 5, "colours": []});
        let node = texbake::TexNode::Leaf(texbake::spec_from_def(&def, false).unwrap());
        let got = density_axes(&node, [1.5, 0.6, 0.06]);
        let want = |side: f64| 12.0 * 5.0 / side;
        for (k, side) in got.iter().zip([1.5, 0.6, 0.06]) {
            assert!((k - want(side)).abs() < 1e-6, "{side} m: {k}");
        }
        // a flat sheet: the axis with no extent asks for nothing
        assert_eq!(density_axes(&node, [1.5, 0.6, 0.0])[2], 0.0);
    }

    #[test]
    fn the_fine_texels_follow_the_frame_of_a_pattern() {
        let axes = |v: serde_json::Value| {
            let node = texbake::TexNode::Leaf(texbake::region_spec_from_def(&v, false).unwrap());
            density_axes(&node, [1.0; 3])
        };
        // 12 texels for each unit of the scale of the leaf
        let near_of = |kind: &str, got: [f64; 3], want: [f64; 3]| {
            let full = 12.0 * texbake::pitch_scale(Some(kind), 0.01);
            let ok = got.iter().zip(want).all(|(g, w)| (g - w * full).abs() < 1e-6 * full);
            assert!(ok, "{got:?} for {want:?} of {full}");
        };
        let near = |got, want| near_of("rings", got, want);
        let up = [[0.0; 3], [0.0, 0.0, 1.0], [0.0, 1.0, 0.0]];
        // a wave changes along the normal of its frame only, and `X` is the default
        let wave = |f: serde_json::Value, stretch: f64| {
            axes(serde_json::json!({"pattern": "wave", "pitch": 0.01, "colours": [],
                "frame": f, "stretch": stretch}))
        };
        near_of("wave", wave(serde_json::Value::Null, 1.0), [1.0, 0.0, 0.0]);
        near_of("wave", wave(serde_json::json!(up), 1.0), [0.0, 0.0, 1.0]);
        near_of("wave", wave(serde_json::json!(up), 4.0), [0.0, 0.0, 0.25]);
        // a rounded right angle leaves no pattern on the other axes
        let turned = [[0.0; 3], [6e-17, 0.0, 1.0], [0.0, 1.0, 0.0]];
        assert_eq!(wave(serde_json::json!(turned), 1.0)[0], 0.0);
        // rings change across the trunk; a fibre is long along it; a turn of an even
        // pattern changes nothing
        let leaf = |kind: &str, f: [[f64; 3]; 3], stretch: f64| {
            axes(serde_json::json!({"pattern": kind, "pitch": 0.01, "colours": [],
                "frame": f, "stretch": stretch}))
        };
        near(leaf("rings", up, 1.0), [1.0, 1.0, 0.0]);
        near(leaf("noise", up, 20.0), [1.0, 1.0, 0.05]);
        near(leaf("noise", [[0.0; 3], [0.6, 0.0, 0.8], [0.0, 1.0, 0.0]], 1.0), [1.0; 3]);
    }

    #[test]
    fn the_normal_slope_is_per_metre_whatever_the_atlas_and_the_part() {
        // A height ramp of 1 per metre along X on a quad of 2 m and on a quad
        // of 0.2 m, each at two atlas sizes: one slope everywhere,
        // `BUMP_RELIEF_M · 1`. The old gain read the slope per bbox unit.
        let want = texbake::normal_rgb(texbake::BUMP_RELIEF_M * 1.0, 0.0);
        let mut seen = Vec::new();
        for (len, size) in [(2.0, 256), (2.0, 512), (0.2, 256), (0.2, 512)] {
            let tris = quad(0, [0.0, 0.0, 0.0], [len, 0.0, 0.0], [0.0, len, 0.0]);
            let at = Atlas::layout(&tris, &[100.0], Some(size), 1024);
            let img = at.bake_normal(&tris, |_, p, _| p[0]);
            let i = ((at.size / 2) * at.size + at.size / 2) as usize * 3;
            seen.push([img.rgb[i], img.rgb[i + 1], img.rgb[i + 2]]);
        }
        for s in &seen {
            for k in 0..3 {
                assert!(
                    (i32::from(s[k]) - i32::from(want[k])).abs() <= 1,
                    "{seen:?} vs {want:?}"
                );
            }
        }
    }

    /// Each empty texel takes the colour that is near it: the left half of a raster does not take
    /// the colour of the right half, as it does from the mean.
    #[test]
    fn an_empty_texel_takes_the_colour_near_it() {
        let (n, rows) = (20, 12);
        let mut v = vec![[0.0; 3]; n * rows];
        let mut set = vec![false; n * rows];
        for j in 0..rows {
            for (i, c) in [(2, 0.2), (n - 1, 0.8)] {
                v[j * n + i] = [c; 3];
                set[j * n + i] = true;
            }
        }
        spread(&mut v, &set, n, rows);
        for j in 0..rows {
            assert!((0..8).all(|i| v[j * n + i] == [0.2; 3]), "{:?}", &v[j * n..j * n + n]);
            assert!((16..n).all(|i| v[j * n + i] == [0.8; 3]), "{:?}", &v[j * n..j * n + n]);
        }
    }
}
