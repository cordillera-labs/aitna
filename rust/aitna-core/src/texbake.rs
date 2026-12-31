//! The procedural-pattern RASTERIZER: a `TextureDef` becomes a PNG.
//!
//! # Why this module exists
//!
//! The Blender reference builds one shader-node graph per pattern
//! (`render.py::_tex_color_socket`). glTF has no shader graph, so a node graph
//! cannot ride into a GLB. The measured consequence is in `P-tex-report.md`:
//! Blender's own glTF exporter drops the graph and writes a material with NO
//! `baseColorFactor` at all, which a viewer reads as flat white. The reference
//! GLB therefore carries LESS of the author's intent than a baked raster does.
//!
//! So this module does not reproduce a node graph. It rasterizes the pattern
//! the author asked for, and the gate (`grammar_freeze/texture_equiv.py`) grades
//! it against a golden raster of that same intent, baked reference-side in pure
//! Python. `DECISIONS.md` carries the ruling; the residual gaps are in
//! `TECH_DEBT.md`.
//!
//! # The pattern contract
//!
//! Every function below is a pure map from a coordinate `(x, y)` in the
//! texture's own space to a linear RGB triple. `s` is the repeat count the
//! `TextureDef` asks for — `scale:` (repeats across the region) or `1 / pitch`
//! (repeats per metre). The bake writes ONE unit cell of that space,
//! `(x, y) ∈ [0, 1]²`, into the image, and the glTF sampler repeats it. So a
//! `uv:chart` coordinate that runs past 1 tiles, exactly as the reference's
//! mapping node does.
//!
//! | pattern | `f(x, y)` |
//! |---|---|
//! | `checker` | base where `⌊sx⌋` and `⌊sy⌋` share parity, else accent |
//! | `grid` | accent within the mortar band `m = 0.04` of a unit cell edge |
//! | `dots` | accent inside a Voronoi F1 disc, `smoothstep` over `[0.26, 0.34]` |
//! | `voronoi` | base → accent by the Voronoi F1 distance |
//! | `wave` | base → accent by `½ + ½·sin(20 s x / π)` |
//! | `noise` | fBm gradient noise, 4 octaves |
//! | `gradient` | `clamp(s x, 0, 1)` |
//!
//! The three constants that are not free — the mortar width, the dot
//! thresholds, and the wave's `20 / π` — come from the reference's own node
//! settings, so a baked pattern reads at the same grain as the Blender render.
//!
//! Voronoi runs in 2-D here and in 3-D in Blender (Blender samples the `z = 0`
//! slice of a 3-D cell field). The slice of a 3-D field is still a cell field,
//! so the two agree in kind and not cell for cell. `TECH_DEBT.md` records it.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use serde_json::Value;

use crate::link;
use crate::png;

/// One baked raster: 8-bit RGB, row-major, top row first, plus the PNG bytes.
#[derive(Clone, Debug)]
pub struct Image {
    pub w: u32,
    pub h: u32,
    /// `w · h · 3` bytes. sRGB-encoded for a colour channel, linear for a
    /// data channel (roughness, metallic) — glTF reads the two differently.
    pub rgb: Vec<u8>,
}

impl Image {
    pub fn png(&self) -> Vec<u8> {
        png::encode_rgb8(self.w, self.h, &self.rgb)
    }
}

/// The eight pattern kinds a `TextureDef` can name, plus the loud marker the
/// reference shows for an image it could not load.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Checker,
    Grid,
    Dots,
    Voronoi,
    Wave,
    Noise,
    Gradient,
    /// Growth rings about the normal of the frame.
    Rings,
    /// `_missing_checker` — magenta and near-black at scale 8. RESEARCH.md:
    /// "A failed image import renders MAGENTA/black, not a silent flat colour."
    MissingTexture,
}

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Kind::Checker => "checker",
            Kind::Grid => "grid",
            Kind::Dots => "dots",
            Kind::Voronoi => "voronoi",
            Kind::Wave => "wave",
            Kind::Noise => "noise",
            Kind::Gradient => "gradient",
            Kind::Rings => "rings",
            Kind::MissingTexture => "missing_texture",
        }
    }
}

/// A `TextureDef` reduced to what the rasterizer reads.
#[derive(Clone, Debug)]
pub struct TexSpec {
    pub kind: Kind,
    /// Repeats across one unit of the texture's coordinate space.
    pub scale: f64,
    pub base: [f64; 3],
    pub accent: [f64; 3],
    /// False when the author gave no `colours:` and the pattern outputs its own
    /// grey factor — `noise` and `gradient` alone (`tex_info`'s `colors: null`).
    pub two_tone: bool,
    /// `range:` — the `[lo, hi]` remap the reference applies ONCE at the
    /// texture output.
    pub range: Option<(f64, f64)>,
    /// The lattice period of the random patterns (noise, voronoi, dots), in
    /// cells: the hash wraps its lattice index modulo this, so the unit cell
    /// tiles with no seam. 0 = no wrap (a region bake, which never tiles).
    pub period: i32,
    /// The METRIC length of the unit cell, in metres, for a `pitch:` leaf
    /// ([`metric_tile`]): the writer maps metres ÷ this to UV, and the REPEAT
    /// sampler tiles the cell. `None` for a region (`scale:`) bake.
    pub tile_m: Option<f64>,
    /// True for a `pitch:` leaf: its SOLID reading ([`solid_coord`]) reads
    /// metres, `scale` = `1 / pitch`. False for a `scale:` leaf, which reads the
    /// part's bounding box.
    pub metric: bool,
    /// `frame:` — `[origin, normal, up]` of the SOLID reading, or `None` for the
    /// default frame.
    pub frame: Option<[[f64; 3]; 3]>,
    /// `stretch:` — how many times longer the SOLID reading is along the normal of
    /// the frame. 1 for a leaf that states none.
    pub stretch: f64,
}

/// The frame of a leaf that states none: `[origin, normal, up]`.
const DEFAULT_FRAME: [[f64; 3]; 3] = [[0.0; 3], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]];

/// The axes `(y × z, y, z)` of a frame `[origin, z, y]`.
fn turn([_, z, y]: [[f64; 3]; 3]) -> [[f64; 3]; 3] {
    let x = [
        y[1] * z[2] - y[2] * z[1],
        y[2] * z[0] - y[0] * z[2],
        y[0] * z[1] - y[1] * z[0],
    ];
    [x, y, z]
}

impl TexSpec {
    /// How fast the SOLID reading changes along each texture-space axis, as a share of its rate
    /// with no `stretch:`; 0 is an axis with no pattern. A `wave` in the default frame is
    /// `[1, 0, 0]`. A fibre along `X` with `stretch: 30` is `[1/30, 1, 1]`.
    pub fn rates(&self) -> [f64; 3] {
        let axes = turn(self.frame.unwrap_or(DEFAULT_FRAME));
        let long = 1.0 / self.stretch;
        let own = match self.kind {
            Kind::Wave => [0.0, 0.0, long],
            Kind::Rings => [1.0, 1.0, 0.0],
            _ => [1.0, 1.0, long],
        };
        [0, 1, 2].map(|k| {
            let r = (0..3)
                .map(|i| (own[i] * axes[i][k]).powi(2))
                .sum::<f64>()
                .sqrt();
            // the rounding of a right angle is not a pattern
            if r > 1e-6 {
                r
            } else {
                0.0
            }
        })
    }

    /// The origin of the frame and its axes `(y × z, y, z)`, for a SOLID reading that is
    /// not the default one.
    pub(crate) fn axes(&self) -> Option<([f64; 3], [[f64; 3]; 3])> {
        if self.frame.is_none() && self.stretch == 1.0 {
            return None;
        }
        let f = self.frame.unwrap_or(DEFAULT_FRAME);
        Some((f[0], turn(f)))
    }
}

/// The seamless metric TILE a `pitch:` leaf bakes: `(scale, period, tile_m)`.
///
/// `pitch: p` is one pattern repeat every `p` metres (the reference reads
/// Blender's Object coordinate × `1 / p`). A region bake packs `1 / p` repeats
/// into one cell over the region's box span, which is metric only for a 1 m
/// span (TECH_DEBT, "`pitch:` on a box projection"). The tile instead holds a
/// WHOLE number of pattern periods, so it repeats with no seam, and its length
/// `tile_m` is `scale · p`:
///
/// | kind | cells per tile | why |
/// |---|---|---|
/// | checker | 2 | one parity period |
/// | grid | 1 | `frac` already repeats per cell |
/// | dots, voronoi, noise | 8 | the hash lattice wraps mod 8, so 8 cells hide the repeat |
/// | wave | π²/10 | one band, so `tile_m` is `p` |
///
/// `gradient` has no period (`clamp(x·s)`), so it keeps the region bake.
pub fn metric_tile(kind: Kind, pitch: f64) -> Option<(f64, i32, f64)> {
    let p = link::max(pitch, 1e-6);
    let (scale, period) = match kind {
        Kind::Checker => (2.0, 0),
        Kind::Grid => (1.0, 0),
        Kind::Dots | Kind::Voronoi | Kind::Noise => (8.0, 8),
        // one band is one pitch
        Kind::Wave => return Some((WAVE_SCALE, 0, p)),
        Kind::Gradient | Kind::Rings | Kind::MissingTexture => return None,
    };
    Some((scale, period, link::mul(scale, p)))
}

/// The length of one `wave` band at scale 1: `1 / WAVE_CYCLES`.
const WAVE_SCALE: f64 = std::f64::consts::PI * std::f64::consts::PI / 10.0;

/// The `scale` of a `pitch:` leaf, so that the pattern repeats each `pitch` metres. A `wave` of
/// scale 1 has a band of [`WAVE_SCALE`] units, and each other pattern repeats each unit
/// (AF-293). Python twin: `texfield.pitch_scale`.
pub fn pitch_scale(pattern: Option<&str>, pitch: f64) -> f64 {
    let band = if pattern == Some("wave") {
        WAVE_SCALE
    } else {
        1.0
    };
    link::div(band, link::max(pitch, 1e-6))
}

impl TexSpec {
    /// The leaf as the 2-D reading draws it on a `uv:chart` TILE.
    ///
    /// A tile holds the chart unit cell `[0, 1)²` and the sampler repeats it:
    /// at the wrap of a cylinder wall (the angle `u` closes at 1), and where
    /// the height `v` runs past 1. A kernel with no period at the leaf scale
    /// shows a seam there. This function gives the kernel a period of the
    /// whole unit cell, so the tile repeats with no seam:
    ///
    /// | kind | rule |
    /// |---|---|
    /// | noise, voronoi, dots | `n = max(1, ⌊scale + ½⌋)` cells per unit; `scale = n`; the lattice wraps modulo `n` |
    /// | wave | `c = max(1, ⌊scale·10/π² + ½⌋)` whole cycles per unit; `scale = c·π²/10` |
    /// | checker, grid, gradient | unchanged: the author's own count |
    ///
    /// A `checker` with an odd count has two like squares side by side at the
    /// wrap, and a `gradient` is a ramp; the author chose both. A `pitch:`
    /// leaf (`metric`) keeps its own metric period and is unchanged.
    pub fn for_chart(mut self) -> TexSpec {
        if self.metric || self.period > 0 {
            return self;
        }
        match self.kind {
            Kind::Noise | Kind::Voronoi | Kind::Dots => {
                let n = (self.scale + 0.5).floor().clamp(1.0, MAX_CHART_CELLS);
                self.scale = n;
                self.period = n as i32;
            }
            Kind::Wave => {
                let c = (self.scale * WAVE_CYCLES + 0.5)
                    .floor()
                    .clamp(1.0, MAX_CHART_CELLS);
                self.scale = c / WAVE_CYCLES;
            }
            _ => {}
        }
        self
    }
}

/// The largest whole cell count [`TexSpec::for_chart`] gives a kernel. The
/// lattice period shifts left once per octave, so the bound keeps `i32` safe.
const MAX_CHART_CELLS: f64 = 1_048_576.0;

/// The metric tile length of an IMAGE `pitch:` leaf: one image per `p` metres.
pub fn image_tile_m(t: &Value) -> Option<f64> {
    t.get("pitch").and_then(Value::as_f64).filter(|p| *p > 0.0)
}

/// Read a `TextureDef` wire record. Returns `None` for an image-backed texture
/// that LOADS: the raster then belongs to the image file, not to this module.
/// An image-backed texture that does NOT load returns the missing-texture
/// marker, because the reference shows the marker and not the image.
pub fn spec_from_def(t: &Value, image_loads: bool) -> Option<TexSpec> {
    spec_from_def_in(t, image_loads, true)
}

/// [`spec_from_def`] with a `pitch:` leaf baked over the REGION (`1 / p`
/// repeats in one cell, no tile): the coordinate space a decal footprint and a
/// mixed-space metallic-roughness pack still need.
pub fn region_spec_from_def(t: &Value, image_loads: bool) -> Option<TexSpec> {
    spec_from_def_in(t, image_loads, false)
}

/// The loud magenta-and-black missing-texture marker, with no `range:`. A
/// realizer shows it in place of a texture it cannot build, never a flat
/// colour (RESEARCH.md).
pub fn missing_marker() -> TexSpec {
    TexSpec {
        kind: Kind::MissingTexture,
        scale: 8.0,
        base: [1.0, 0.0, 1.0],
        accent: [0.03, 0.03, 0.03],
        two_tone: true,
        range: None,
        period: 0,
        tile_m: None,
        metric: false,
        frame: None,
        stretch: 1.0,
    }
}

fn spec_from_def_in(t: &Value, image_loads: bool, metric: bool) -> Option<TexSpec> {
    let pitch = t.get("pitch").and_then(Value::as_f64).filter(|p| *p != 0.0);
    let scale = match pitch {
        Some(p) => pitch_scale(t.get("pattern").and_then(Value::as_str), p),
        None => link::max(t.get("scale").and_then(Value::as_f64).unwrap_or(1.0), 1e-4),
    };
    let colors: Vec<[f64; 3]> = t
        .get("colours")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|c| {
                    let v = c.as_array()?;
                    Some([v[0].as_f64()?, v[1].as_f64()?, v[2].as_f64()?])
                })
                .collect()
        })
        .unwrap_or_default();
    let two_tone = colors.len() >= 2;
    let (base, accent) = if two_tone {
        (colors[0], colors[1])
    } else {
        ([0.75, 0.75, 0.75], [0.18, 0.18, 0.18])
    };
    let range = t.get("range").and_then(Value::as_array).and_then(|r| {
        if r.len() >= 2 {
            Some((r[0].as_f64()?, r[1].as_f64()?))
        } else {
            None
        }
    });
    let has_image = t
        .get("image")
        .and_then(Value::as_str)
        .map(|s| !s.is_empty())
        .unwrap_or(false);
    if has_image {
        if image_loads {
            return None;
        }
        return Some(TexSpec {
            range,
            ..missing_marker()
        });
    }
    let kind = match t
        .get("pattern")
        .and_then(Value::as_str)
        .unwrap_or("checker")
    {
        "checker" | "" => Kind::Checker,
        "grid" => Kind::Grid,
        "dots" => Kind::Dots,
        "voronoi" => Kind::Voronoi,
        "wave" => Kind::Wave,
        "noise" => Kind::Noise,
        "rings" => Kind::Rings,
        // gradient, and any unrecognised word, land here — the reference's
        // final `else` branch does the same.
        _ => Kind::Gradient,
    };
    // R14 (DECISIONS, the texture-sort plan §2.7): `range:` remaps the
    // pattern's RAW field `p`, as the cheatsheet says. With no `colours:` the
    // five two-tone patterns default to the grey ends (0.75, 0.18), which IS
    // `remap(p, 0.75, 0.18)`, their default range. A stated `range:` replaces
    // that default, so the grey ends become (lo, hi) and the output remap is
    // not applied a second time: `remap(p, lo, hi) = mix(lo, hi, p)`. Before
    // R14 the remap ran AFTER the grey defaults, so `range: (0.22, 0.4)`
    // spanned about 0.25 to 0.36, inverted. `noise` and `gradient` already
    // output `p` with no colours (default range (0, 1)), so they keep the
    // output remap.
    let (base, accent, range) = match (two_tone, range, kind) {
        (
            false,
            Some((lo, hi)),
            Kind::Checker | Kind::Grid | Kind::Dots | Kind::Voronoi | Kind::Wave,
        ) => ([lo; 3], [hi; 3], None),
        _ => (base, accent, range),
    };
    let (scale, period, tile_m) = match pitch.filter(|_| metric).and_then(|p| metric_tile(kind, p))
    {
        Some((s, period, t)) => (s, period, Some(t)),
        None => (scale, 0, None),
    };
    Some(TexSpec {
        kind,
        scale,
        base,
        accent,
        two_tone,
        range,
        period,
        tile_m,
        metric: pitch.is_some(),
        frame: t
            .get("frame")
            .and_then(|f| serde_json::from_value(f.clone()).ok()),
        stretch: t.get("stretch").and_then(Value::as_f64).unwrap_or(1.0),
    })
}

// ---------------------------------------------------------------------------
// noise
// ---------------------------------------------------------------------------

/// An integer hash. Both the Rust rasterizer and the Python golden run THIS
/// arithmetic, so the two noise fields agree bit for bit and the gate grades
/// the pattern, not the pseudo-random source.
fn hash2(x: i32, y: i32) -> u32 {
    let mut h = (x as u32).wrapping_mul(374_761_393) ^ (y as u32).wrapping_mul(668_265_263);
    h ^= h >> 13;
    h = h.wrapping_mul(1_274_126_177);
    h ^ (h >> 16)
}

fn rand01(x: i32, y: i32, salt: i32) -> f64 {
    hash2(
        x.wrapping_add(salt.wrapping_mul(7919)),
        y.wrapping_sub(salt.wrapping_mul(104_729)),
    ) as f64
        / 4_294_967_296.0
}

fn fade(t: f64) -> f64 {
    t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
}

/// Perlin gradient noise on the unit lattice, in `[-1, 1]`.
fn perlin(x: f64, y: f64, period: i32) -> f64 {
    let xi = x.floor();
    let yi = y.floor();
    let (fx, fy) = (x - xi, y - yi);
    let (ix, iy) = (xi as i32, yi as i32);
    let grad = |cx: i32, cy: i32, dx: f64, dy: f64| {
        let a = rand01(wrap(cx, period), wrap(cy, period), 1) * std::f64::consts::TAU;
        libm::cos(a) * dx + libm::sin(a) * dy
    };
    let (u, v) = (fade(fx), fade(fy));
    let n00 = grad(ix, iy, fx, fy);
    let n10 = grad(ix + 1, iy, fx - 1.0, fy);
    let n01 = grad(ix, iy + 1, fx, fy - 1.0);
    let n11 = grad(ix + 1, iy + 1, fx - 1.0, fy - 1.0);
    let a = n00 + u * (n10 - n00);
    let b = n01 + u * (n11 - n01);
    a + v * (b - a)
}

/// Four-octave fBm, mapped to `[0, 1]`.
/// A lattice index wrapped modulo `period` cells, so a tile of `period` cells
/// repeats with no seam; `period == 0` leaves the lattice unbounded.
fn wrap(c: i32, period: i32) -> i32 {
    if period > 0 {
        c.rem_euclid(period)
    } else {
        c
    }
}

fn fbm(x: f64, y: f64, period: i32) -> f64 {
    let mut sum = 0.0;
    let mut amp = 1.0;
    let mut norm = 0.0;
    let mut f = 1.0;
    for octave in 0..4 {
        // octave k samples at 2^k × the lattice, so its period is 2^k cells
        sum += amp * perlin(x * f, y * f, period << octave);
        norm += amp;
        amp *= 0.5;
        f *= 2.0;
    }
    (0.5 + 0.5 * sum / norm).clamp(0.0, 1.0)
}

/// Voronoi F1: the distance to the nearest feature point of the unit lattice,
/// each cell's point jittered by `randomness`.
fn voronoi_f1(x: f64, y: f64, randomness: f64, period: i32) -> f64 {
    let (cx, cy) = (x.floor() as i32, y.floor() as i32);
    let mut best = f64::INFINITY;
    for dy in -1..=1 {
        for dx in -1..=1 {
            let (gx, gy) = (cx + dx, cy + dy);
            let (hx, hy) = (wrap(gx, period), wrap(gy, period));
            let px = gx as f64 + 0.5 + randomness * (rand01(hx, hy, 2) - 0.5);
            let py = gy as f64 + 0.5 + randomness * (rand01(hx, hy, 3) - 0.5);
            let d = (px - x) * (px - x) + (py - y) * (py - y);
            if d < best {
                best = d;
            }
        }
    }
    best.sqrt()
}

fn smoothstep(e0: f64, e1: f64, x: f64) -> f64 {
    let t = ((x - e0) / (e1 - e0).max(1e-12)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn mix3(a: [f64; 3], b: [f64; 3], t: f64) -> [f64; 3] {
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ]
}

/// The pattern, evaluated at one point of the texture's coordinate space.
/// Returns LINEAR RGB. `phase` moves the bands of a `wave` or of `rings`, 1 for one band.
fn sample_phased(spec: &TexSpec, x: f64, y: f64, phase: f64) -> [f64; 3] {
    let s = spec.scale;
    let c = match spec.kind {
        Kind::Checker | Kind::MissingTexture => {
            let (a, b) = ((x * s).floor() as i64, (y * s).floor() as i64);
            if a.rem_euclid(2) == b.rem_euclid(2) {
                spec.base
            } else {
                spec.accent
            }
        }
        Kind::Grid => {
            const M: f64 = 0.04;
            let fx = (x * s).rem_euclid(1.0);
            let fy = (y * s).rem_euclid(1.0);
            if !(M..=1.0 - M).contains(&fx) || !(M..=1.0 - M).contains(&fy) {
                spec.accent
            } else {
                spec.base
            }
        }
        Kind::Dots => {
            let d = voronoi_f1(x * s, y * s, 0.35, spec.period);
            mix3(spec.base, spec.accent, 1.0 - smoothstep(0.26, 0.34, d))
        }
        Kind::Voronoi => {
            let d = voronoi_f1(x * s, y * s, 1.0, spec.period).clamp(0.0, 1.0);
            mix3(spec.base, spec.accent, d)
        }
        Kind::Wave => {
            let f = 0.5
                + 0.5
                    * libm::sin(
                        x * s * 20.0 / std::f64::consts::PI + 2.0 * std::f64::consts::PI * phase,
                    );
            mix3(spec.base, spec.accent, f.clamp(0.0, 1.0))
        }
        // about the middle of the region
        Kind::Rings => {
            let (dx, dy) = ((x - 0.5) * s, (y - 0.5) * s);
            let f = saw((dx * dx + dy * dy).sqrt() + phase);
            if spec.two_tone {
                mix3(spec.base, spec.accent, f)
            } else {
                [f, f, f]
            }
        }
        Kind::Noise => {
            let f = fbm(x * s, y * s, spec.period);
            if spec.two_tone {
                mix3(spec.base, spec.accent, f)
            } else {
                [f, f, f]
            }
        }
        Kind::Gradient => {
            let f = (x * s).clamp(0.0, 1.0);
            if spec.two_tone {
                mix3(spec.base, spec.accent, f)
            } else {
                [f, f, f]
            }
        }
    };
    match spec.range {
        // `_apply_tex_range`: out = lo + (hi − lo)·c, per component, once.
        Some((lo, hi)) => [
            lo + (hi - lo) * c[0],
            lo + (hi - lo) * c[1],
            lo + (hi - lo) * c[2],
        ],
        None => c,
    }
}

// ---------------------------------------------------------------------------
// the SOLID reading (composed-surface-appearance plan §5, §6.2)
// ---------------------------------------------------------------------------
//
// Operational semantics § appearance, "The pattern kernels", is the normative
// text; `aitna/texfield.py` is the Python twin. These kernels use integer
// hashing, `floor`, the four basic operations and `sqrt`, and no libm, so the
// Rust field and the Python field agree to the last bit.

/// The 3-D lattice hash. Each input is a lattice index read modulo 2³².
fn hash3(x: i64, y: i64, z: i64) -> u32 {
    let mut h = (x as u32).wrapping_mul(374_761_393)
        ^ (y as u32).wrapping_mul(668_265_263)
        ^ (z as u32).wrapping_mul(2_246_822_519);
    h ^= h >> 13;
    h = h.wrapping_mul(1_274_126_177);
    h ^ (h >> 16)
}

/// [`hash3`] of a salted cell, in `[0, 1)`.
fn rand3(x: i64, y: i64, z: i64, salt: i64) -> f64 {
    hash3(x + salt * 7919, y - salt * 104_729, z + salt * 15_731) as f64 / 4_294_967_296.0
}

/// The twelve edge directions of the cube: the gradient set of [`perlin3`].
const GX: [f64; 12] = [
    1.0, -1.0, 1.0, -1.0, 1.0, -1.0, 1.0, -1.0, 0.0, 0.0, 0.0, 0.0,
];
const GY: [f64; 12] = [
    1.0, 1.0, -1.0, -1.0, 0.0, 0.0, 0.0, 0.0, 1.0, -1.0, 1.0, -1.0,
];
const GZ: [f64; 12] = [
    0.0, 0.0, 0.0, 0.0, 1.0, 1.0, -1.0, -1.0, 1.0, 1.0, -1.0, -1.0,
];

/// The gain of the 3-D fBm about ½. It gives the 3-D fBm the standard
/// deviation of the 2-D one (about 0.067), so a threshold an author set on
/// `noise` covers about the same area.
pub const FBM3_GAIN: f64 = 0.4;

/// The offset of the lattice kinds: a box face on a lattice plane of the
/// bbox-normalized coordinate cuts each cell at its middle.
pub const LATTICE_OFFSET: f64 = 0.5;

fn lerp(a: f64, b: f64, t: f64) -> f64 {
    a + t * (b - a)
}

/// Gradient noise on the unit lattice of ℝ³, in about `[-1, 1]`.
fn perlin3(x: f64, y: f64, z: f64) -> f64 {
    let (xi, yi, zi) = (x.floor(), y.floor(), z.floor());
    let (fx, fy, fz) = (x - xi, y - yi, z - zi);
    let (ix, iy, iz) = (xi as i64, yi as i64, zi as i64);
    let g = |a: i64, b: i64, c: i64, dx: f64, dy: f64, dz: f64| {
        let k = (hash3(ix + a, iy + b, iz + c) % 12) as usize;
        GX[k] * dx + GY[k] * dy + GZ[k] * dz
    };
    let (u, v, w) = (fade(fx), fade(fy), fade(fz));
    let x00 = lerp(g(0, 0, 0, fx, fy, fz), g(1, 0, 0, fx - 1.0, fy, fz), u);
    let x10 = lerp(
        g(0, 1, 0, fx, fy - 1.0, fz),
        g(1, 1, 0, fx - 1.0, fy - 1.0, fz),
        u,
    );
    let x01 = lerp(
        g(0, 0, 1, fx, fy, fz - 1.0),
        g(1, 0, 1, fx - 1.0, fy, fz - 1.0),
        u,
    );
    let x11 = lerp(
        g(0, 1, 1, fx, fy - 1.0, fz - 1.0),
        g(1, 1, 1, fx - 1.0, fy - 1.0, fz - 1.0),
        u,
    );
    lerp(lerp(x00, x10, v), lerp(x01, x11, v), w)
}

/// Four octaves of [`perlin3`], lacunarity 2, gain ½, mapped to `[0, 1]`.
fn fbm3(x: f64, y: f64, z: f64) -> f64 {
    let mut s = 0.0;
    let mut amp = 1.0;
    let mut norm = 0.0;
    let mut f = 1.0;
    for _ in 0..4 {
        s += amp * perlin3(x * f, y * f, z * f);
        norm += amp;
        amp *= 0.5;
        f *= 2.0;
    }
    (0.5 + FBM3_GAIN * (s / norm)).clamp(0.0, 1.0)
}

/// The distance to the nearest feature point of the unit lattice of ℝ³. The
/// point of cell `c` is `c + ½ + randomness·(r − ½)` per axis, with `r` from
/// [`rand3`] at salts 2, 3 and 4.
fn voronoi_f1_3(x: f64, y: f64, z: f64, randomness: f64) -> f64 {
    let (cx, cy, cz) = (x.floor() as i64, y.floor() as i64, z.floor() as i64);
    let mut best = f64::INFINITY;
    for dz in -1..=1 {
        for dy in -1..=1 {
            for dx in -1..=1 {
                let (gx, gy, gz) = (cx + dx, cy + dy, cz + dz);
                let px = gx as f64 + 0.5 + randomness * (rand3(gx, gy, gz, 2) - 0.5);
                let py = gy as f64 + 0.5 + randomness * (rand3(gx, gy, gz, 3) - 0.5);
                let pz = gz as f64 + 0.5 + randomness * (rand3(gx, gy, gz, 4) - 0.5);
                let d = (px - x) * (px - x) + (py - y) * (py - y) + (pz - z) * (pz - z);
                if d < best {
                    best = d;
                }
            }
        }
    }
    best.sqrt()
}

/// The periodic band profile of `wave`, in `[0, 1]`, one period per unit of
/// `t`: ½ at `t = 0`, 1 at `t = ¼`, 0 at `t = ¾`. The smoothstep of a triangle
/// wave, so it has a zero slope at each crest and trough, and no `sin`.
fn band(t: f64) -> f64 {
    let q = t + 0.25;
    let q = q - q.floor();
    let d = 2.0 * q - 1.0;
    let tri = 1.0 - d.max(-d);
    tri * tri * (3.0 - 2.0 * tri)
}

/// One `wave` period per `10 / π²` units of `q_z`: the band frequency of
/// `sin(20 s x / π)` in the 2-D reading.
const WAVE_CYCLES: f64 = 10.0 / (std::f64::consts::PI * std::f64::consts::PI);

/// The kernel coordinate `q` of a SOLID leaf at the texture-space point `p` of
/// a part whose texture-space bounding box is `lo` + `span`.
///
/// The default frame has normal `+X` and up `+Z` in object space, so its local
/// axes are `x = Y`, `y = Z` and `z = X`. A `pitch:` leaf reads metres,
/// `q = local(p)·scale` (`scale = 1 / pitch`). A `scale:` leaf reads the
/// bounding box mapped to `[0, 1]` per axis, `q = scale·local(g)`, with ½ on an
/// axis whose span is 0.
pub fn solid_coord(spec: &TexSpec, p: [f64; 3], lo: [f64; 3], span: [f64; 3]) -> [f64; 3] {
    let s = spec.scale;
    if let Some((c, axes)) = spec.axes() {
        return framed_coord(spec, c, axes, p, lo, span);
    }
    let g = if spec.metric {
        p
    } else {
        let n = |k: usize| {
            if span[k] > 1e-12 {
                (p[k] - lo[k]) / span[k]
            } else {
                0.5
            }
        };
        [n(0), n(1), n(2)]
    };
    [g[1] * s, g[2] * s, g[0] * s]
}

/// [`solid_coord`] of a leaf with a `frame:` (`texfield.framed_coord`): the frame
/// has the origin `c`, and the axes `a` = (y × z, y, z) with z its normal and y its
/// up. A `pitch:` leaf reads `q_i = a_i · (p − c) · s`. A `scale:` leaf reads the box
/// of the part as the axes see it: `a_i · p` mapped to `[0, 1]` over the eight corners
/// of the box. So its origin has no effect. `stretch:` divides the coordinate along the
/// normal.
fn framed_coord(
    spec: &TexSpec,
    c: [f64; 3],
    axes: [[f64; 3]; 3],
    p: [f64; 3],
    lo: [f64; 3],
    span: [f64; 3],
) -> [f64; 3] {
    let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let mut q = axes.map(|a| {
        if spec.metric {
            return dot(a, [p[0] - c[0], p[1] - c[1], p[2] - c[2]]) * spec.scale;
        }
        let t = dot(a, [p[0] - lo[0], p[1] - lo[1], p[2] - lo[2]]);
        let e = [a[0] * span[0], a[1] * span[1], a[2] * span[2]];
        let low = e[0].min(0.0) + e[1].min(0.0) + e[2].min(0.0);
        let wide = e[0].abs() + e[1].abs() + e[2].abs();
        (if wide <= 1e-12 { 0.5 } else { (t - low) / wide }) * spec.scale
    });
    q[2] /= spec.stretch;
    q
}

/// A face lies ACROSS a lattice axis when its unit normal has this length along the axis.
pub(crate) const ACROSS: f64 = 1.0 - 1e-6;

/// The step from a face into the body, in cells. It is wider than the rounding of a
/// coordinate, so a face that lies in a cell border has ONE side for all its texels.
pub(crate) const INSIDE: f64 = 1e-3;

/// The kernel coordinate `q` of a `checker`, a `grid` or a `dots` on a face with the
/// outward unit normal `n` in texture space (op-sem, "A face across the cells").
///
/// A flat face can lie across a lattice axis, at any height of a cell. It then reads the
/// MIDDLE of the cell on its inner side: along that axis the cell has no line there, all its
/// dots, and no border that the rounding decides. Another face keeps `q`. A zero `n` is a
/// sample with no face. `texfield.on_flat_face` is the twin.
fn on_flat_face(spec: &TexSpec, q: [f64; 3], n: [f64; 3]) -> [f64; 3] {
    if !matches!(
        spec.kind,
        Kind::Checker | Kind::Grid | Kind::Dots | Kind::MissingTexture
    ) {
        return q;
    }
    let along = match spec.axes() {
        Some((_, axes)) => axes.map(|a| a[0] * n[0] + a[1] * n[1] + a[2] * n[2]),
        None => [n[1], n[2], n[0]],
    };
    [0, 1, 2].map(|k| {
        if along[k].abs() < ACROSS {
            return q[k];
        }
        (q[k] + LATTICE_OFFSET - INSIDE.copysign(along[k])).floor() + 0.5 - LATTICE_OFFSET
    })
}

/// The outward unit normal, in texture space, of a triangle with the texture-space corners
/// `tex`. `turned` says that the texture-space map of the triangle reverses the orientation
/// (a mirrored copy). A triangle with no area gives zero.
pub fn face_normal(tex: &[[f64; 3]; 3], turned: bool) -> [f64; 3] {
    let e = |k: usize| [0, 1, 2].map(|i| tex[k][i] - tex[0][i]);
    let (a, b) = (e(1), e(2));
    let n = [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ];
    let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
    if len <= 0.0 {
        return [0.0; 3];
    }
    n.map(|c| if turned { -c / len } else { c / len })
}

/// The field of `rings` at `t` rings: 0 at the start of a ring, up to 1 at its end.
fn saw(t: f64) -> f64 {
    t - t.floor()
}

/// The SOLID reading of a leaf at the kernel coordinate `q` ([`solid_coord`]).
/// Returns LINEAR RGB. The colour, `range:` and `phase` rules are those of [`sample`].
fn sample3_phased(spec: &TexSpec, q: [f64; 3], phase: f64) -> [f64; 3] {
    let lattice = matches!(
        spec.kind,
        Kind::Checker
            | Kind::Grid
            | Kind::Dots
            | Kind::Voronoi
            | Kind::Noise
            | Kind::MissingTexture
    );
    let [x, y, z] = if lattice {
        [
            q[0] + LATTICE_OFFSET,
            q[1] + LATTICE_OFFSET,
            q[2] + LATTICE_OFFSET,
        ]
    } else {
        q
    };
    let c = match spec.kind {
        Kind::Checker | Kind::MissingTexture => {
            let sum = x.floor() + y.floor() + z.floor();
            if sum.rem_euclid(2.0) == 0.0 {
                spec.base
            } else {
                spec.accent
            }
        }
        Kind::Grid => {
            const M: f64 = 0.04;
            let line = |v: f64| {
                let f = v - v.floor();
                !(M..=1.0 - M).contains(&f)
            };
            if line(x) || line(y) || line(z) {
                spec.accent
            } else {
                spec.base
            }
        }
        Kind::Dots => {
            let d = voronoi_f1_3(x, y, z, 0.35);
            mix3(spec.base, spec.accent, 1.0 - smoothstep(0.26, 0.34, d))
        }
        Kind::Voronoi => {
            let d = voronoi_f1_3(x, y, z, 1.0).clamp(0.0, 1.0);
            mix3(spec.base, spec.accent, d)
        }
        Kind::Wave => mix3(spec.base, spec.accent, band(z * WAVE_CYCLES + phase)),
        Kind::Rings => {
            let f = saw((x * x + y * y).sqrt() + phase);
            if spec.two_tone {
                mix3(spec.base, spec.accent, f)
            } else {
                [f, f, f]
            }
        }
        Kind::Noise => {
            let f = fbm3(x, y, z);
            if spec.two_tone {
                mix3(spec.base, spec.accent, f)
            } else {
                [f, f, f]
            }
        }
        Kind::Gradient => {
            let f = z.clamp(0.0, 1.0);
            if spec.two_tone {
                mix3(spec.base, spec.accent, f)
            } else {
                [f, f, f]
            }
        }
    };
    match spec.range {
        Some((lo, hi)) => [
            lo + (hi - lo) * c[0],
            lo + (hi - lo) * c[1],
            lo + (hi - lo) * c[2],
        ],
        None => c,
    }
}

/// Linear → sRGB, the transfer function glTF names for a colour texture: 0 to 1.
pub fn srgb_code(c: f64) -> f64 {
    let c = c.clamp(0.0, 1.0);
    if c <= 0.003_130_8 {
        12.92 * c
    } else {
        1.055 * libm::pow(c, 1.0 / 2.4) - 0.055
    }
}

/// [`srgb_code`] in 8 bits.
pub fn srgb(c: f64) -> u8 {
    (srgb_code(c) * 255.0 + 0.5) as u8
}

pub(crate) fn linear8(c: f64) -> u8 {
    (c.clamp(0.0, 1.0) * 255.0 + 0.5) as u8
}

/// The default raster size. 256 px carries a `scale: 36` band (the corpus
/// maximum on a decal) at 7 px a cell, and compresses to under 3 KiB.
pub const PX: u32 = 256;

/// The automatic procedural bake budget. Keep the default cheap for broad
/// surfaces, but allocate pixels for repeated high-frequency motifs.
pub const AUTO_MAX_PX: u32 = 1024;

/// The share of the asked density that an automatic raster must hold: 12 of the 48
/// texels for one repeat of a `wave` or a `noise`. A raster of [`AUTO_MAX_PX`] that
/// holds less gives way to a larger one, of at most [`FINE_MAX_ROWS`].
pub const AUTO_HOLD: f64 = 0.25;

/// The same share for a pattern with hard edges (`dots`, `grid`, `checker`): 20 texels
/// for one repeat of a dot.
pub const EDGE_HOLD: f64 = 0.5;

/// The most columns of an automatic raster of a fine pattern.
pub const FINE_MAX_PX: u32 = 4096;

/// The most rows of an automatic raster of a fine pattern, and the largest automatic
/// tile. A bake of 4096 × 4096 took 593 MB of wasm memory and 25 s (measured 2026-12-29), and
/// a phone ends a page before that. The command has the same limit, so that
/// it writes the file that the browser writes.
pub const FINE_MAX_ROWS: u32 = 2048;

/// The largest raster side of a bake by texel length ([`TexRes::Texel`]).
pub const TEXEL_MAX_PX: u32 = 4096;

/// How an export chooses the size of its procedural rasters.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub enum TexRes {
    /// From the frequency of each pattern, up to [`AUTO_MAX_PX`]. A solid material that
    /// loses visible detail at that size gets a larger raster, inside the budget of the
    /// file ([`crate::raster_budget`]).
    #[default]
    Auto,
    /// [`TexRes::Auto`] with a largest side that the author gives (`--texture-size`). It
    /// takes the place of the limit of the target.
    AtMost(u32),
    /// One fixed side for every raster: a quick preview of the IDE.
    Px(u32),
    /// The length of one texel on the surface, in metres. The raster of a solid
    /// material follows the size of its parts ([`crate::atlas::Atlas::layout_texel`]),
    /// up to [`TEXEL_MAX_PX`]. A tile takes its automatic size.
    Texel(f64),
}

impl TexRes {
    /// The largest side of a raster that asks for `px`.
    pub fn limit(self, px: u32) -> u32 {
        match self {
            TexRes::Px(n) => n,
            TexRes::AtMost(n) => px.min(n),
            _ => px,
        }
    }

    /// The side that the caller gives: a limit, or a fixed side.
    pub fn stated(self) -> Option<u32> {
        match self {
            TexRes::Px(n) | TexRes::AtMost(n) => Some(n),
            _ => None,
        }
    }

    /// True when the exporter chooses the sizes.
    pub fn chooses(self) -> bool {
        matches!(self, TexRes::Auto | TexRes::AtMost(_))
    }

    /// The fixed raster side, when there is one.
    pub fn px(self) -> Option<u32> {
        match self {
            TexRes::Px(n) => Some(n),
            _ => None,
        }
    }
}

impl From<Option<u32>> for TexRes {
    /// The option of an author: at most this size.
    fn from(size: Option<u32>) -> Self {
        size.map_or(TexRes::Auto, TexRes::AtMost)
    }
}

/// Choose a power-of-two raster resolution from the *effective* procedural
/// frequency (including `pitch:`). Each repeat needs enough independent
/// texels that its thin features survive bilinear filtering; noise and waves
/// need more than checkerboards. No image-backed texture is downscaled here.
///
/// Callers may override this with a validated fixed size. A raster of 1024 is
/// enough while it holds [`AUTO_HOLD`] of the need; a finer pattern gets a larger one.
pub fn auto_resolution(spec: &TexSpec) -> u32 {
    let per_repeat = match spec.kind {
        Kind::Noise | Kind::Wave | Kind::Rings => 48.0,
        Kind::Grid | Kind::Dots | Kind::Voronoi => 40.0,
        Kind::Checker | Kind::Gradient | Kind::MissingTexture => 28.0,
    };
    let need = (spec.scale * per_repeat).ceil().max(PX as f64);
    let fine = need * crate::atlas::hold(&TexNode::Leaf(spec.clone()));
    if fine > f64::from(AUTO_MAX_PX) {
        return (fine.min(f64::from(FINE_MAX_ROWS)) as u32).next_power_of_two();
    }
    (need.min(AUTO_MAX_PX as f64) as u32)
        .next_power_of_two()
        .clamp(PX, AUTO_MAX_PX)
}

/// Supersampling factor. 2×2 removes the stair-step a hard checker edge shows
/// at 7 px a cell, at 4× the sample count and no size cost.
const SS: u32 = 2;

/// Bake one unit cell of a per-sample function of the region coordinate.
///
/// `color` picks the transfer function: a colour channel writes sRGB, a data
/// channel (roughness, metallic) writes linear, because glTF reads the two
/// differently and a mislabelled channel is a silent gamma error.
fn bake_with(px: u32, color: bool, f: impl Fn(f64, f64) -> [f64; 3]) -> Image {
    let mut rgb = Vec::with_capacity((px * px * 3) as usize);
    // High-resolution tiles need fewer subpixel samples, and a 2048-pixel
    // procedural bake would otherwise quadruple the cost of every noise octave.
    let ss = if px >= 1024 { 1 } else { SS };
    let n = (ss * ss) as f64;
    for j in 0..px {
        for i in 0..px {
            let mut acc = [0.0f64; 3];
            for sj in 0..ss {
                for si in 0..ss {
                    let x = (i as f64 + (si as f64 + 0.5) / ss as f64) / px as f64;
                    let y = (j as f64 + (sj as f64 + 0.5) / ss as f64) / px as f64;
                    let c = f(x, y);
                    acc[0] += c[0];
                    acc[1] += c[1];
                    acc[2] += c[2];
                }
            }
            for c in acc {
                rgb.push(if color { srgb(c / n) } else { linear8(c / n) });
            }
        }
    }
    Image { w: px, h: px, rgb }
}

/// The mask `_fp_side` carves for one decal layer's footprint, at a point
/// `(u, v)` already expressed in THAT layer's own tangent-frame model units:
/// 1 at the footprint's centre, 0 past its edge, `_decal_mask_socket`'s 1 %
/// feather in between so a hard edge does not alias at bake resolution.
fn decal_mask(is_disc: bool, hw: f64, hh: f64, u: f64, v: f64) -> f64 {
    let feather = (0.01 * hw.min(hh)).max(1e-4);
    if is_disc {
        let d = (u * u + v * v).sqrt();
        1.0 - smoothstep(hw - feather, hw + feather, d)
    } else {
        (1.0 - smoothstep(hw - feather, hw + feather, u.abs()))
            * (1.0 - smoothstep(hh - feather, hh + feather, v.abs()))
    }
}

/// One layer of a (possibly STACKED) flush decal, in its own mark's tangent
/// frame — `o`, `tu`, `tv` place that frame in the part's MODEL space
/// (`aitna_core::finish::Decal::frame`), which is what lets
/// [`bake_decal_stack`] map one layer's texel into another's.
#[derive(Clone, Copy)]
pub struct DecalLayer<'a> {
    pub is_disc: bool,
    pub hw: f64,
    pub hh: f64,
    pub o: [f64; 3],
    pub tu: [f64; 3],
    pub tv: [f64; 3],
    pub color: [f64; 3],
    /// The texture of the layer, in the metres of its footprint.
    pub pattern: Option<&'a TexNode>,
    /// The picture of an `image:` decal. It replaces `color` and `pattern`.
    pub image: Option<&'a DecalImage>,
}

impl DecalLayer<'_> {
    /// The half size of the box round the footprint along `tu` and `tv`, which a layer with a turn
    /// of its own does not share.
    fn reach(&self, tu: [f64; 3], tv: [f64; 3]) -> (f64, f64) {
        if (self.tu, self.tv) == (tu, tv) {
            return (self.hw, self.hh);
        }
        let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
        let along = |t| self.hw * dot(self.tu, t).abs() + self.hh * dot(self.tv, t).abs();
        (along(tu), along(tv))
    }
}

/// The picture of an `image:` decal: it fills the footprint ONCE, and its alpha cuts the
/// mask (`render.py::_decal_image_nodes`).
pub struct DecalImage {
    pub w: u32,
    pub h: u32,
    /// `w · h · 4` bytes, RGBA, the top row first.
    pub rgba: Vec<u8>,
    pub decode: Decode,
    pub nearest: bool,
}

impl DecalImage {
    /// The colour and the alpha at the footprint point `(x, y)`, each in `-1..=1` with `y`
    /// up. Outside the picture the alpha is 0. The filter blends colour times alpha, so a
    /// transparent texel gives no fringe of its own colour.
    fn at(&self, x: f64, y: f64) -> ([f64; 3], f64) {
        let (u, v) = (
            (0.5 + 0.5 * x) * self.w as f64,
            (0.5 - 0.5 * y) * self.h as f64,
        );
        let texel = |i: f64, j: f64| -> [f64; 4] {
            if i < 0.0 || j < 0.0 || i >= self.w as f64 || j >= self.h as f64 {
                return [0.0; 4];
            }
            let o = (j as usize * self.w as usize + i as usize) * 4;
            let a = self.rgba[o + 3] as f64 / 255.0;
            let c = |k: usize| self.decode.value(self.rgba[o + k]) * a;
            [c(0), c(1), c(2), a]
        };
        let p = if self.nearest {
            texel(u.floor(), v.floor())
        } else {
            // Texel `i` has its centre at `i + 0.5`. The border takes the edge texel.
            let near = |t: f64, n: u32| t.clamp(0.5, n as f64 - 0.5) - 0.5;
            let (fu, fv) = (near(u, self.w), near(v, self.h));
            let (i, j) = (fu.floor(), fv.floor());
            let (tx, ty) = (fu - i, fv - j);
            let mut p = [0.0; 4];
            for (di, dj, k) in [
                (0.0, 0.0, (1.0 - tx) * (1.0 - ty)),
                (1.0, 0.0, tx * (1.0 - ty)),
                (0.0, 1.0, (1.0 - tx) * ty),
                (1.0, 1.0, tx * ty),
            ] {
                if k > 0.0 {
                    let t = texel(i + di, j + dj);
                    (0..4).for_each(|c| p[c] += t[c] * k);
                }
            }
            p
        };
        let out = x.abs() > 1.0 || y.abs() > 1.0 || p[3] <= 0.0;
        if out {
            return ([0.0; 3], 0.0);
        }
        ([p[0] / p[3], p[1] / p[3], p[2] / p[3]], p[3])
    }
}

/// The sentinel `finish::Decal::footprint_uv` writes for a corner banished
/// off-chart (a face whose normal points away from its mark). Far outside any
/// reasonable model extent, so it survives the raw-offset → normalized-`[0,1]`
/// remap `decal_stack_frame`/[`normalize_decal_uv`] apply and still clamps to
/// the sampler's edge afterward.
pub const DECAL_UV_OFF: [f64; 2] = [1.0e4, 1.0e4];

/// The frame a STACKED decal's composite raster shares with the UV that
/// samples it: an origin and tangent basis (the FIRST layer's), and the
/// `(u, v)` bounds that fit EVERY layer's own footprint margin.
///
/// A single decal normalizes to its OWN margin and that is enough. A stacked
/// one cannot: `gallery/decal_placard` marks `band`, `hot`, `ring`, `plate` at
/// DIFFERENT centres on the SAME face, so a frame sized to only one of them
/// crops every other layer's corners out of `[0, 1]` before the bake ever sees
/// them (TECH_DEBT.md, "A STACKED flush decal keeps only the top layer's
/// raster"). This is the shared reference both `bake_decal_stack` (the image)
/// and the UV writer (`aitna-wasm::realize::gltf_material`'s TEXCOORD_0 pass)
/// read, so a texel and the vertex that samples it always agree on where it is.
pub fn decal_stack_frame(layers: &[DecalLayer], margin: f64) -> DecalFrame {
    let r = layers
        .first()
        .expect("decal_stack_frame: empty layer stack");
    let (o, tu, tv) = (r.o, r.tu, r.tv);
    let (mut min_u, mut max_u) = (f64::INFINITY, f64::NEG_INFINITY);
    let (mut min_v, mut max_v) = (f64::INFINITY, f64::NEG_INFINITY);
    for l in layers {
        let d = [l.o[0] - o[0], l.o[1] - o[1], l.o[2] - o[2]];
        let cu = d[0] * tu[0] + d[1] * tu[1] + d[2] * tu[2];
        let cv = d[0] * tv[0] + d[1] * tv[1] + d[2] * tv[2];
        let (eu, ev) = l.reach(tu, tv);
        let (eu, ev) = (eu * margin, ev * margin);
        min_u = min_u.min(cu - eu);
        max_u = max_u.max(cu + eu);
        min_v = min_v.min(cv - ev);
        max_v = max_v.max(cv + ev);
    }
    DecalFrame {
        o,
        tu,
        tv,
        min_u,
        max_u,
        min_v,
        max_v,
    }
}

/// See [`decal_stack_frame`].
pub struct DecalFrame {
    pub o: [f64; 3],
    pub tu: [f64; 3],
    pub tv: [f64; 3],
    pub min_u: f64,
    pub max_u: f64,
    pub min_v: f64,
    pub max_v: f64,
}

/// A vertex's RAW footprint offset (`finish::Decal::footprint_uv`, in the
/// LAST layer that touched it own tangent-frame model units) → the `[0, 1]`
/// TEXCOORD_0 that samples `decal_stack_frame`'s image. `last` is that same
/// last layer, so this can turn and shift `raw` into the SHARED frame that
/// `decal_stack_frame` used. `DECAL_UV_OFF` passes through
/// unchanged: it is already far outside `[0, 1]` and must stay that way.
pub fn normalize_decal_uv(raw: [f64; 2], last: &DecalLayer, frame: &DecalFrame) -> [f64; 2] {
    if raw[0] >= 1.0e3 {
        return DECAL_UV_OFF;
    }
    let d = [
        last.o[0] - frame.o[0],
        last.o[1] - frame.o[1],
        last.o[2] - frame.o[2],
    ];
    let shift_u = d[0] * frame.tu[0] + d[1] * frame.tu[1] + d[2] * frame.tu[2];
    let shift_v = d[0] * frame.tv[0] + d[1] * frame.tv[1] + d[2] * frame.tv[2];
    let turned = |t: [f64; 3]| {
        (0..3)
            .map(|k| (raw[0] * last.tu[k] + raw[1] * last.tv[k]) * t[k])
            .sum()
    };
    // a mark of a `radial` has a turn of its own
    let raw = match (last.tu, last.tv) == (frame.tu, frame.tv) {
        true => raw,
        false => [turned(frame.tu), turned(frame.tv)],
    };
    let u = raw[0] + shift_u;
    let v = raw[1] + shift_v;
    [
        (u - frame.min_u) / (frame.max_u - frame.min_u).max(1e-9),
        (v - frame.min_v) / (frame.max_v - frame.min_v).max(1e-9),
    ]
}

/// The flush-decal COMPOSITE raster, N layers deep.
///
/// `render.py::build_decal_material` mixes each decal's BSDF over whatever the
/// face ALREADY carries, so a SECOND decal landing on a first decal's faces
/// composites onto that first composite, and the reference's node tree
/// genuinely stacks (TECH_DEBT.md, "A STACKED flush decal keeps only the top
/// layer's raster" — this function is the fix). glTF has no shader graph, so
/// the stack bakes to ONE raster, framed by [`decal_stack_frame`] so every
/// layer's own footprint fits inside it: a CLAMP_TO_EDGE sampler shows `host`
/// everywhere no layer reaches.
///
/// For each texel, `p` is the MODEL point the shared frame's `(u, v)` names
/// (`o + u·tu + v·tv`). Every layer bottom-to-top then re-projects that SAME
/// model point into ITS OWN frame — `((p − o)·tu, (p − o)·tv)` — so a lower
/// layer's mask and pattern are evaluated at the geometrically correct spot
/// even when its footprint sits at a different centre or a different size
/// than another layer's. Compositing walks bottom to top, exactly mirroring
/// the reference's Mix-Shader chain: each layer's colour replaces whatever is
/// under it, inside its own mask, and the layer below shows through outside it.
///
/// `margin` is the caller's, so the mask lands on the same fraction of the
/// image the UV bake normalized by.
pub fn bake_decal_stack(layers: &[DecalLayer], host: [f64; 3], margin: f64, px: u32) -> Image {
    let lin = decal_stack_linear(layers, host, margin, px);
    let rgb = lin.iter().flatten().map(|c| srgb(*c)).collect();
    Image { w: px, h: px, rgb }
}

/// The layers of a decal without their host, for a host whose colour is a field.
///
/// The composite is affine in the colour of the host: `c = paint + keep · host`. So the bake
/// over black gives `paint`, and the bake over white gives `keep`.
pub struct DecalSheet {
    px: usize,
    texels: Vec<([f64; 3], f64)>,
}

impl DecalSheet {
    pub fn new(layers: &[DecalLayer], margin: f64, px: u32) -> DecalSheet {
        let paint = decal_stack_linear(layers, [0.0; 3], margin, px);
        let white = decal_stack_linear(layers, [1.0; 3], margin, px);
        let keep = |(p, w): ([f64; 3], [f64; 3])| (p, w[0] - p[0]);
        DecalSheet {
            px: px as usize,
            texels: paint.into_iter().zip(white).map(keep).collect(),
        }
    }

    /// The colour at the raster coordinate `uv`, `v` down, over a host of the colour `host`.
    /// Outside the raster there is only the host.
    pub fn over(&self, uv: [f64; 2], host: [f64; 3]) -> [f64; 3] {
        if !uv.iter().all(|c| (0.0..=1.0).contains(c)) {
            return host;
        }
        let near = |c: f64| {
            let c = (c * self.px as f64 - 0.5).clamp(0.0, (self.px - 1) as f64);
            (c as usize, (c as usize + 1).min(self.px - 1), c.fract())
        };
        let ((i0, i1, x), (j0, j1, y)) = (near(uv[0]), near(uv[1]));
        let mut out = [0.0; 3];
        for (i, j, w) in [
            (i0, j0, (1.0 - x) * (1.0 - y)),
            (i1, j0, x * (1.0 - y)),
            (i0, j1, (1.0 - x) * y),
            (i1, j1, x * y),
        ] {
            let (paint, keep) = self.texels[j * self.px + i];
            for k in 0..3 {
                out[k] += w * (paint[k] + keep * host[k]);
            }
        }
        out
    }
}

/// The linear colours of [`bake_decal_stack`], the top row first.
fn decal_stack_linear(
    layers: &[DecalLayer],
    host: [f64; 3],
    margin: f64,
    px: u32,
) -> Vec<[f64; 3]> {
    let frame = decal_stack_frame(layers, margin);
    let n = (SS * SS) as f64;
    // A texel reads only the layers whose footprint can touch it, so a field of many marks costs
    // little more than one mark. The box is a texel larger than the footprint and its feather.
    let (span_u, span_v) = (frame.max_u - frame.min_u, frame.max_v - frame.min_v);
    let boxes: Vec<([f64; 2], [f64; 2])> = (layers.iter())
        .map(|l| {
            let at = |t: [f64; 3]| (0..3).map(|k| (l.o[k] - frame.o[k]) * t[k]).sum::<f64>();
            let (eu, ev) = l.reach(frame.tu, frame.tv);
            let (cu, cv) = (at(frame.tu), at(frame.tv));
            let (ru, rv) = (
                eu * 1.02 + 2e-4 + span_u / px as f64,
                ev * 1.02 + 2e-4 + span_v / px as f64,
            );
            ([cu - ru, cu + ru], [cv - rv, cv + rv])
        })
        .collect();
    let mut out = Vec::with_capacity((px * px) as usize);
    for j in 0..px {
        let v = frame.max_v - (j as f64 + 0.5) / px as f64 * span_v;
        let row: Vec<usize> = (0..layers.len())
            .filter(|&k| boxes[k].1[0] <= v && v <= boxes[k].1[1])
            .collect();
        for i in 0..px {
            let u = frame.min_u + (i as f64 + 0.5) / px as f64 * span_u;
            let near = |k: &&usize| boxes[**k].0[0] <= u && u <= boxes[**k].0[1];
            if !row.iter().any(|k| near(&k)) {
                out.push(host);
                continue;
            }
            let mut acc = [0.0f64; 3];
            for sj in 0..SS {
                for si in 0..SS {
                    let fx = (i as f64 + (si as f64 + 0.5) / SS as f64) / px as f64;
                    let fy = (j as f64 + (sj as f64 + 0.5) / SS as f64) / px as f64;
                    // back to the SHARED frame's model units, the space the UV
                    // bake normalizes into, then to the model point itself.
                    let u = frame.min_u + fx * (frame.max_u - frame.min_u);
                    let v = frame.max_v - fy * (frame.max_v - frame.min_v);
                    let p = [
                        frame.o[0] + u * frame.tu[0] + v * frame.tv[0],
                        frame.o[1] + u * frame.tu[1] + v * frame.tv[1],
                        frame.o[2] + u * frame.tu[2] + v * frame.tv[2],
                    ];
                    let mut c = host;
                    for layer in row.iter().filter(near).map(|&k| &layers[k]) {
                        let d = [p[0] - layer.o[0], p[1] - layer.o[1], p[2] - layer.o[2]];
                        let lu = d[0] * layer.tu[0] + d[1] * layer.tu[1] + d[2] * layer.tu[2];
                        let lv = d[0] * layer.tv[0] + d[1] * layer.tv[1] + d[2] * layer.tv[2];
                        let mask = decal_mask(layer.is_disc, layer.hw, layer.hh, lu, lv);
                        if mask <= 0.0 {
                            continue;
                        }
                        // The decal's own texture reads the SAME footprint
                        // coordinates the reference's `uv_mode="decal"` reads,
                        // in model units, so its scale means repeats per metre
                        // there.
                        let (lc, alpha) = match (layer.image, layer.pattern) {
                            (Some(im), _) => im.at(lu / layer.hw, lv / layer.hh),
                            (None, Some(node)) => (sample_node(node, lu, lv), 1.0),
                            (None, None) => (layer.color, 1.0),
                        };
                        let mask = mask * alpha;
                        for k in 0..3 {
                            c[k] += (lc[k] - c[k]) * mask;
                        }
                    }
                    for k in 0..3 {
                        acc[k] += c[k];
                    }
                }
            }
            out.push(acc.map(|c| c / n));
        }
    }
    out
}

// ---------------------------------------------------------------------------
// an author's own image
// ---------------------------------------------------------------------------

fn b64_decode(s: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(s.len() * 3 / 4);
    let mut acc = 0u32;
    let mut n = 0u32;
    for c in s.bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' => break,
            b' ' | b'\n' | b'\r' | b'\t' => continue,
            _ => return None,
        } as u32;
        acc = (acc << 6) | v;
        n += 6;
        if n >= 8 {
            n -= 8;
            out.push((acc >> n) as u8);
        }
    }
    Some(out)
}

/// What an exporter says about an image that it cannot use. A path is there in full, and
/// inline data by its first characters.
pub fn image_failure(spec: &str, why: &str) -> String {
    let label: String = if spec.starts_with("data:") && spec.chars().count() > 60 {
        spec.chars().take(60).chain(['…']).collect()
    } else {
        spec.to_string()
    };
    format!("the image `{label}` did not load: {why}")
}

/// An `image:` texture's own bytes, ready to ride in the GLB buffer, with the
/// glTF mime type.
///
/// glTF names PNG and JPEG as the two formats a viewer must read, so any other
/// format returns `None` and the material keeps its factor. The reference
/// accepts an external path OR an inline `data:` URI; a browser build resolves
/// only the second, because it has no file system.
pub fn embedded_image(
    spec: &str,
    base_dir: Option<&std::path::Path>,
) -> Option<(Vec<u8>, &'static str)> {
    let (bytes, hint) = if let Some(rest) = spec.strip_prefix("data:") {
        let (header, b64) = rest.split_once(',')?;
        (
            b64_decode(b64)?,
            header.split(';').next().unwrap_or("").to_string(),
        )
    } else {
        let p = std::path::PathBuf::from(spec);
        let full = match (p.is_absolute(), base_dir) {
            (false, Some(d)) => d.join(&p),
            _ => p,
        };
        let ext = full
            .extension()
            .map(|e| e.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        (std::fs::read(&full).ok()?, ext)
    };
    // The magic numbers decide, not the label: a mislabelled data URI would
    // otherwise put JPEG bytes behind an `image/png` mime type.
    if bytes.starts_with(&[0x89, b'P', b'N', b'G']) {
        Some((bytes, "image/png"))
    } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some((bytes, "image/jpeg"))
    } else {
        let _ = hint;
        None
    }
}

// ---------------------------------------------------------------------------
// the box unwrap
// ---------------------------------------------------------------------------

/// The BOX unwrap: an explicit UV set that stands in for Blender's GENERATED
/// coordinates.
///
/// `uv:box` is the default projection and the survey's stated hard case. The
/// reference reads `ShaderNodeTexCoord`'s **Generated** output — the part's own
/// bounding box normalized to `[0, 1]³` — and the image node projects it in BOX
/// mode, which picks the plane the face faces. glTF materials sample a UV set
/// and nothing else, so the projection must happen at bake time.
///
/// This function does exactly what the BOX node does, once, per TRIANGLE: it
/// normalizes the position by the part's bounding box, picks the axis the
/// triangle normal is most parallel to, and drops that component. It turns one coordinate on three
/// sides, so a picture is never mirrored from outside ([`box_project`]). The result is
/// one `(u, v)` per triangle CORNER, so a triangle on the `+x` wall and a
/// triangle on the `+z` cap can disagree at the vertex they share. A per-vertex
/// UV cannot express that disagreement, which is why the GLB writer un-indexes
/// a textured part.
///
/// Blender BLENDS the three projections over a small angular band; this picks
/// one. The seam a hard pick leaves sits exactly on the box edge, where the
/// blend is 50/50 and the geometry creases anyway.
/// The `uv:generated` unwrap of an IMAGE leaf: the reference's FLAT image
/// projection of Blender's Generated coordinate, so every face reads the
/// bbox-normalized `(x, y)` and drops `z`, whatever its normal. A side face
/// therefore shows the image's edge row stretched along `z`, as in Blender.
pub fn generated_uv(pos: &[[f64; 3]], tris: &[[u32; 3]]) -> Vec<[f64; 2]> {
    let (lo, span) = bbox(pos);
    let norm = |p: &[f64; 3], k: usize| {
        if span[k] > 1e-12 {
            (p[k] - lo[k]) / span[k]
        } else {
            0.5
        }
    };
    tris.iter()
        .flat_map(|t| t.iter().map(|&i| pos[i as usize]))
        .map(|p| [norm(&p, 0), norm(&p, 1)])
        .collect()
}

fn bbox(pos: &[[f64; 3]]) -> ([f64; 3], [f64; 3]) {
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for p in pos {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    (lo, [hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]])
}

/// The box unwrap in METRES: the same dominant-axis projection as [`box_uv`],
/// measured from the mesh's bbox minimum and NOT normalized by its span, so a
/// metric tile (`TexSpec::tile_m`) repeats every `pitch` metres on any part.
pub fn metric_box_uv(pos: &[[f64; 3]], tris: &[[u32; 3]]) -> Vec<[f64; 2]> {
    let (lo, _) = bbox(pos);
    let metres = |p: &[f64; 3]| [p[0] - lo[0], p[1] - lo[1], p[2] - lo[2]];
    box_project(pos, tris, metres, Some(0.0))
}

/// One `(u, v)` per triangle corner: drop the component of the triangle's
/// dominant normal axis from `coord(vertex)`.
///
/// Seen from outside, `u` runs to the right and `v` up, so `u × v` is the normal `n̂` on each of the
/// six sides: `v` is `+Z` on a wall, `+Y` on the top and `−Y` on the bottom, and `u` is `+X` on
/// `±Z`, as on a chart. A coordinate `c` that runs the other way is `turn − c`: `turn` is 1 for a
/// part of the box, and 0 for metres, which repeat. With no `turn`, each coordinate runs along its axis.
fn box_project(
    pos: &[[f64; 3]],
    tris: &[[u32; 3]],
    coord: impl Fn(&[f64; 3]) -> [f64; 3],
    turn: Option<f64>,
) -> Vec<[f64; 2]> {
    let mut out = Vec::with_capacity(tris.len() * 3);
    for t in tris {
        let (a, b, c) = (pos[t[0] as usize], pos[t[1] as usize], pos[t[2] as usize]);
        let e1 = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
        let e2 = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
        let n = [
            e1[1] * e2[2] - e1[2] * e2[1],
            e1[2] * e2[0] - e1[0] * e2[2],
            e1[0] * e2[1] - e1[1] * e2[0],
        ];
        let axis = if n[0].abs() >= n[1].abs() && n[0].abs() >= n[2].abs() {
            0
        } else if n[1].abs() >= n[2].abs() {
            1
        } else {
            2
        };
        for v in [a, b, c] {
            let g = coord(&v);
            let turned = |c: f64| turn.map_or(c, |t| t - c);
            out.push(match (axis, n[axis] < 0.0) {
                (0, false) => [g[1], g[2]],
                (0, true) => [turned(g[1]), g[2]],
                (1, false) => [turned(g[0]), g[2]],
                (1, true) => [g[0], g[2]],
                (_, false) => [g[0], g[1]],
                (_, true) => [g[0], turned(g[1])],
            });
        }
    }
    out
}

pub fn box_uv(pos: &[[f64; 3]], tris: &[[u32; 3]]) -> Vec<[f64; 2]> {
    part_uv(pos, tris, Some(1.0))
}

/// The box unwrap of a travelling `flow:` trace: the band runs along the same axis on two opposite
/// sides, so it goes round the part and does not turn back.
pub fn flow_uv(pos: &[[f64; 3]], tris: &[[u32; 3]]) -> Vec<[f64; 2]> {
    part_uv(pos, tris, None)
}

fn part_uv(pos: &[[f64; 3]], tris: &[[u32; 3]], turn: Option<f64>) -> Vec<[f64; 2]> {
    let (lo, span) = bbox(pos);
    let part = |p: &[f64; 3]| {
        let mut g = [0.5; 3];
        for k in 0..3 {
            if span[k] > 1e-12 {
                g[k] = (p[k] - lo[k]) / span[k];
            }
        }
        g
    };
    box_project(pos, tris, part, turn)
}

/// The packed metallic-roughness raster glTF asks for: roughness in G, metallic
/// in B, R unused.
///
/// A channel with no texture writes 1.0, so its FACTOR carries the authored
/// scalar and the product is right either way. Both channels are data, not
/// colour, so the image stays linear.
///
/// A colour on a scalar channel reduces by [`luminance`] (DECISIONS, ruling
/// R3), which is also what the Blender reference wires (`RGBToBW`).
fn bake_mr_with<F, G>(rough: Option<F>, metal: Option<G>, px: u32) -> Image
where
    F: Fn(f64, f64) -> [f64; 3],
    G: Fn(f64, f64) -> [f64; 3],
{
    let n = (SS * SS) as f64;
    let mut rgb = Vec::with_capacity((px * px * 3) as usize);
    for j in 0..px {
        for i in 0..px {
            let mut g = 0.0;
            let mut b = 0.0;
            for sj in 0..SS {
                for si in 0..SS {
                    let x = (i as f64 + (si as f64 + 0.5) / SS as f64) / px as f64;
                    let y = (j as f64 + (sj as f64 + 0.5) / SS as f64) / px as f64;
                    g += rough.as_ref().map_or(1.0, |f| luminance(f(x, y)));
                    b += metal.as_ref().map_or(1.0, |f| luminance(f(x, y)));
                }
            }
            rgb.push(0);
            rgb.push(linear8(g / n));
            rgb.push(linear8(b / n));
        }
    }
    Image { w: px, h: px, rgb }
}

/// The scalar a colour reads as on a scalar channel: the luminance `Y` of the
/// working space, linear Rec. 709 primaries with a D65 white (DECISIONS,
/// ruling R3). The weights sum to 1, so a grey reads as its own value.
pub fn luminance(c: [f64; 3]) -> f64 {
    0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]
}

// ---------------------------------------------------------------------------
// the texture tree
// ---------------------------------------------------------------------------
//
// The texture-sort plan (`agent-plans/2026-10-18-texture-sort-and-mapping-law.md`,
// §2.1 to §2.6) makes a channel value a TREE: constants, leaves and operations.
// Step 1 has one operation, `mix(a, b, m)`. This section is the per-sample
// evaluator of that tree. Every baker calls `sample_node` to get the value of a
// texture expression at one coordinate, and the Python twin in
// `grammar_freeze/texture_equiv.py` holds it equal.
//
// Every node samples to an RGB triple in the linear working space. A scalar
// constant `c` is the grey `(c, c, c)`, so a grey mask reads its own value under
// the luminance `L` (`L ∘ g` is the identity).
//
// The coordinate `(x, y)` passed to a node is the REGION coordinate: it runs
// over `[0, 1]²` across the region. Every leaf of one tree gets the same
// coordinate and keeps its own `scale`, `range`, colours and `period`, so one
// tree may hold leaves of different frequencies. A leaf here reads its REGION
// spec ([`region_spec_from_def`]): a `pitch:` leaf is `1 / pitch` repeats in the
// region. The conversion from metres to the region coordinate (the metric unit
// of §2.4) belongs to the realizer, not to this evaluator.

/// How an image leaf turns its bytes into linear values (plan §2.6, R15).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Decode {
    /// The bytes are sRGB-encoded colour: `c ≤ 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055)^2.4`.
    Srgb,
    /// The bytes are data: `byte / 255`.
    Linear,
}

impl Decode {
    /// The value that a byte of the file denotes.
    fn value(self, byte: u8) -> f64 {
        let c = byte as f64 / 255.0;
        match self {
            Decode::Linear => c,
            Decode::Srgb if c <= 0.04045 => c / 12.92,
            Decode::Srgb => libm::pow((c + 0.055) / 1.055, 2.4),
        }
    }
}

/// How an image leaf reconstructs a value between texels (plan §2.6, R6).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Filter {
    /// Bilinear between texel centres, with repeat wrap.
    Linear,
    /// The texel that holds the point, with repeat wrap.
    Nearest,
}

/// A decoded image, ready to sample. It keeps the 8-bit samples and a 256-entry
/// table for the decode, because a 4096 × 4096 grid of `f64` triples would
/// take 400 MB. The table gives the same value as a float grid would.
pub struct ImageGrid {
    pub w: u32,
    pub h: u32,
    rgb: Vec<u8>,
    lut: [f64; 256],
}

impl std::fmt::Debug for ImageGrid {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "ImageGrid({}x{})", self.w, self.h)
    }
}

impl ImageGrid {
    /// Decode PNG bytes. Alpha is ignored (plan R4).
    pub fn from_png(bytes: &[u8], decode: Decode) -> Result<ImageGrid, String> {
        png::decode_rgb8(bytes).map(|d| ImageGrid::from_decoded(d, decode))
    }

    /// An image another decoder already turned into 8-bit RGB (see
    /// [`ImageDecoder`]). The decode `decode` applies to the bytes.
    pub fn from_decoded(d: png::Decoded, decode: Decode) -> ImageGrid {
        let mut lut = [0.0f64; 256];
        for (i, v) in lut.iter_mut().enumerate() {
            *v = decode.value(i as u8);
        }
        ImageGrid {
            w: d.w,
            h: d.h,
            rgb: d.rgb,
            lut,
        }
    }

    /// The decoded triple of the texel at column `i`, row `j`. Row 0 is the
    /// first row stored in the file (the top of the image).
    fn texel(&self, i: i64, j: i64) -> [f64; 3] {
        let i = i.rem_euclid(self.w as i64) as usize;
        let j = j.rem_euclid(self.h as i64) as usize;
        let o = (j * self.w as usize + i) * 3;
        [
            self.lut[self.rgb[o] as usize],
            self.lut[self.rgb[o + 1] as usize],
            self.lut[self.rgb[o + 2] as usize],
        ]
    }

    /// The value at the region coordinate `(x, y)`: column `x · W`, row `y · H`.
    pub fn sample(&self, filter: Filter, x: f64, y: f64) -> [f64; 3] {
        let x = if x.is_finite() { x } else { 0.0 };
        let y = if y.is_finite() { y } else { 0.0 };
        let (u, v) = (x * self.w as f64, y * self.h as f64);
        match filter {
            Filter::Nearest => self.texel(u.floor() as i64, v.floor() as i64),
            Filter::Linear => {
                // Texel `i` has its centre at `i + 0.5`.
                let (fu, fv) = (u - 0.5, v - 0.5);
                let (u0, v0) = (fu.floor(), fv.floor());
                let (tx, ty) = (fu - u0, fv - v0);
                let (i0, j0) = (u0 as i64, v0 as i64);
                let row = |j: i64| mix3(self.texel(i0, j), self.texel(i0 + 1, j), tx);
                mix3(row(j0), row(j0 + 1), ty)
            }
        }
    }
}

/// One node of a texture expression.
#[derive(Clone, Debug)]
pub enum TexNode {
    /// A constant triple. A scalar `c` is `(c, c, c)`.
    Const([f64; 3]),
    /// A procedural leaf, or the missing-texture marker.
    Leaf(TexSpec),
    /// `phase: f` on a `wave` or a `rings` leaf (the first node): the field `f` moves its
    /// bands, 1 for one whole band.
    Phase(Box<TexNode>, Box<TexNode>),
    /// An image leaf with its reconstruction filter.
    Image(Arc<ImageGrid>, Filter),
    /// `mix(a, b, m)(x, y) = a + L(m)·(b − a)`, per component.
    Mix(Box<TexNode>, Box<TexNode>, Box<TexNode>),
    /// `a * b`, per component. The checker admits a product only with one
    /// SCALAR factor, and a scalar node samples a grey triple, so the
    /// component product IS the module action `s·c` (plan §2.3).
    Mul(Box<TexNode>, Box<TexNode>),
    /// `a + b`, per component.
    Add(Box<TexNode>, Box<TexNode>),
    /// `a − b`, per component.
    Sub(Box<TexNode>, Box<TexNode>),
    /// `smoothstep(t, lo, hi)`: `u = clamp((L(t) − lo)/(hi − lo), 0, 1)`, then
    /// the grey `u·u·(3 − 2u)`. `lo ≠ hi`.
    Smoothstep(Box<TexNode>, f64, f64),
    /// `clamp(t, lo, hi)`: the grey `min(max(L(t), lo), hi)`.
    Clamp(Box<TexNode>, f64, f64),
    /// `remap(t, lo, hi)`: `lo + (hi − lo)·t`, per component — the formula of
    /// a leaf's `range:`, so `remap(pattern(p), lo, hi)` and the leaf with
    /// `range: (lo, hi)` sample the same.
    Remap(Box<TexNode>, f64, f64),
}

impl From<TexSpec> for TexNode {
    fn from(spec: TexSpec) -> TexNode {
        TexNode::Leaf(spec)
    }
}

/// The inputs of a surface sample that a texture reads.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Reads {
    /// The 2-D surface coordinate (`uv` or `puv`).
    pub chart: bool,
    /// The position in the texture space of the part (`solid`).
    pub space: bool,
}

impl TexNode {
    /// The texture operands of a node (an operation's tree arguments; a leaf
    /// and a constant have none).
    pub fn children(&self) -> Vec<&TexNode> {
        match self {
            TexNode::Const(_) | TexNode::Leaf(_) | TexNode::Image(..) => Vec::new(),
            TexNode::Mix(a, b, m) => vec![a, b, m],
            TexNode::Mul(a, b) | TexNode::Add(a, b) | TexNode::Sub(a, b) | TexNode::Phase(a, b) => {
                vec![a, b]
            }
            TexNode::Smoothstep(t, ..) | TexNode::Clamp(t, ..) | TexNode::Remap(t, ..) => vec![t],
        }
    }

    /// The inputs that the value depends on: the union over the leaves (ruling S2).
    /// `solid` selects the reading of a procedural leaf, as [`Sample::solid`] does.
    pub fn reads(&self, solid: bool) -> Reads {
        let mut r = Reads {
            chart: matches!(self, TexNode::Image(..)) || matches!(self, TexNode::Leaf(_)) && !solid,
            space: matches!(self, TexNode::Leaf(_)) && solid,
        };
        for c in self.children() {
            let k = c.reads(solid);
            r = Reads {
                chart: r.chart || k.chart,
                space: r.space || k.space,
            };
        }
        r
    }

    /// The value of a texture that reads nothing: it is the same at every point.
    pub fn constant(&self) -> Option<[f64; 3]> {
        (self.reads(true) == Reads::default()).then(|| sample_node(self, 0.0, 0.0))
    }

    /// The tree without the parts that a constant removes: `0 · t` is 0, `1 · t` and `t ± 0`
    /// are `t`, a `mix` by the constant 0 or 1 is that end, and an operation on constants is a
    /// constant. Each rule gives the same value at each sample, so no picture changes, and a
    /// pattern that no sample can show costs no raster (AF-362). `bake.folded` is the twin.
    #[must_use]
    pub fn folded(self) -> TexNode {
        let is = |n: &TexNode, v: f64| matches!(n, TexNode::Const(c) if *c == [v; 3]);
        let f = |n: Box<TexNode>| Box::new(n.folded());
        let out = match self {
            TexNode::Mix(a, b, m) => match (f(a), f(b), f(m)) {
                (a, _, m) if is(&m, 0.0) => return *a,
                // `a + 1 · (b − a)` rounds, so only a constant that the kernel gives back is `b`
                (a, b, m) => TexNode::Mix(a, b, m),
            },
            TexNode::Mul(a, b) => match (f(a), f(b)) {
                (a, b) if is(&a, 0.0) || is(&b, 0.0) => return TexNode::Const([0.0; 3]),
                (a, b) if is(&a, 1.0) => return *b,
                (a, b) if is(&b, 1.0) => return *a,
                (a, b) => TexNode::Mul(a, b),
            },
            TexNode::Add(a, b) => match (f(a), f(b)) {
                (a, b) if is(&a, 0.0) => return *b,
                (a, b) if is(&b, 0.0) => return *a,
                (a, b) => TexNode::Add(a, b),
            },
            TexNode::Sub(a, b) => match (f(a), f(b)) {
                (a, b) if is(&b, 0.0) => return *a,
                (a, b) => TexNode::Sub(a, b),
            },
            TexNode::Smoothstep(t, lo, hi) => TexNode::Smoothstep(f(t), lo, hi),
            TexNode::Clamp(t, lo, hi) => TexNode::Clamp(f(t), lo, hi),
            TexNode::Remap(t, lo, hi) => TexNode::Remap(f(t), lo, hi),
            TexNode::Phase(leaf, by) => match f(by) {
                by if is(&by, 0.0) => return *leaf,
                by => TexNode::Phase(leaf, by),
            },
            n @ (TexNode::Const(_) | TexNode::Leaf(_) | TexNode::Image(..)) => n,
        };
        match out.constant() {
            Some(c) => TexNode::Const(c),
            None => out,
        }
    }

    /// The tree with every leaf that a texel of `texel` metres cannot show as its
    /// mean: a `pitch:` leaf whose repeat is shorter than half a texel, which
    /// the sub-samples of a bake cannot read. Such a leaf aliases into a false coarse
    /// pattern. The mean of each kind that has a simple one is ½ between its two
    /// tones; the other kinds stay as they are.
    pub fn without_finer_than(&self, texel: f64) -> TexNode {
        let b = |n: &TexNode| Box::new(n.without_finer_than(texel));
        match self {
            TexNode::Leaf(s)
                if s.metric
                    && matches!(
                        s.kind,
                        Kind::Wave | Kind::Noise | Kind::Checker | Kind::Rings
                    )
                    && if s.kind == Kind::Wave {
                        s.stretch
                    } else {
                        s.stretch.min(1.0)
                    } / s.scale
                        < 0.5 * texel =>
            {
                let mid = if matches!(s.kind, Kind::Noise | Kind::Rings) && !s.two_tone {
                    [0.5; 3]
                } else {
                    mix3(s.base, s.accent, 0.5)
                };
                TexNode::Const(match s.range {
                    Some((lo, hi)) => mid.map(|c| lo + (hi - lo) * c),
                    None => mid,
                })
            }
            TexNode::Const(_) | TexNode::Leaf(_) | TexNode::Image(..) => self.clone(),
            TexNode::Phase(x, y) => TexNode::Phase(b(x), b(y)),
            TexNode::Mix(x, y, m) => TexNode::Mix(b(x), b(y), b(m)),
            TexNode::Mul(x, y) => TexNode::Mul(b(x), b(y)),
            TexNode::Add(x, y) => TexNode::Add(b(x), b(y)),
            TexNode::Sub(x, y) => TexNode::Sub(b(x), b(y)),
            TexNode::Smoothstep(t, lo, hi) => TexNode::Smoothstep(b(t), *lo, *hi),
            TexNode::Clamp(t, lo, hi) => TexNode::Clamp(b(t), *lo, *hi),
            TexNode::Remap(t, lo, hi) => TexNode::Remap(b(t), *lo, *hi),
        }
    }

    /// The tree with each procedural leaf as [`TexSpec::for_chart`] draws it.
    pub fn for_chart(&self) -> TexNode {
        let b = |n: &TexNode| Box::new(n.for_chart());
        match self {
            TexNode::Const(_) | TexNode::Image(..) => self.clone(),
            TexNode::Leaf(s) => TexNode::Leaf(s.clone().for_chart()),
            TexNode::Phase(x, y) => TexNode::Phase(b(x), b(y)),
            TexNode::Mix(x, y, m) => TexNode::Mix(b(x), b(y), b(m)),
            TexNode::Mul(x, y) => TexNode::Mul(b(x), b(y)),
            TexNode::Add(x, y) => TexNode::Add(b(x), b(y)),
            TexNode::Sub(x, y) => TexNode::Sub(b(x), b(y)),
            TexNode::Smoothstep(t, lo, hi) => TexNode::Smoothstep(b(t), *lo, *hi),
            TexNode::Clamp(t, lo, hi) => TexNode::Clamp(b(t), *lo, *hi),
            TexNode::Remap(t, lo, hi) => TexNode::Remap(b(t), *lo, *hi),
        }
    }
}

/// The deepest tree [`node_from_value`] accepts. It bounds the recursion of the
/// builder and of [`sample_node`].
pub const MAX_TREE_DEPTH: usize = 64;

/// Build the tree for a channel value: a number, a 3-array, a `TextureDef`
/// leaf or a `TexOp` node. Image bytes come from [`embedded_image`]: a path
/// relative to `base_dir`, or a `data:` URI.
///
/// An unknown operation, a malformed value and a JPEG image are each an `Err`.
/// An image that does not load or decode is NOT an error: it becomes the
/// missing-texture marker, as it does for a single leaf. Use
/// [`node_from_value_noted`] to read why.
pub fn node_from_value(v: &Value, base_dir: Option<&Path>) -> Result<TexNode, String> {
    node_from_value_noted(v, base_dir).map(|(n, _)| n)
}

/// [`node_from_value`], and one note per image that became the marker. Each
/// note names the image and the reason.
pub fn node_from_value_noted(
    v: &Value,
    base_dir: Option<&Path>,
) -> Result<(TexNode, Vec<String>), String> {
    node_from_value_with(v, base_dir, None).map(|b| (b.node, b.notes))
}

/// A decoder for the JPEG bytes of an image leaf. The core has no JPEG decoder
/// and no dependency that holds one, so a caller that has a decoder (the
/// `aitna-wasm` realizer has the `image` crate) passes it in. The decoder must
/// refuse an image wider or taller than [`png::MAX_DIM`], as the PNG decoder
/// does.
pub type ImageDecoder<'a> = &'a dyn Fn(&[u8]) -> Result<png::Decoded, String>;

/// A tree that [`node_from_value_with`] built, and what the build read.
#[derive(Debug)]
pub struct BuiltTree {
    pub node: TexNode,
    /// One note per image that became the missing-texture marker.
    pub notes: Vec<String>,
    /// `(path, "sha256:<hex>")` for each PATH image the build read, in the
    /// order of first use. The digest is of the bytes the bake samples
    /// (plan §8.1, §8.3). An inline `data:` image has no entry, because its
    /// bytes are already in the tree.
    pub digests: Vec<(String, String)>,
}

/// [`node_from_value_noted`], with a JPEG decoder and the content digest of
/// each path image. With `jpeg` set to `None`, a JPEG leaf is an `Err`, as in
/// [`node_from_value`].
pub fn node_from_value_with(
    v: &Value,
    base_dir: Option<&Path>,
    jpeg: Option<ImageDecoder<'_>>,
) -> Result<BuiltTree, String> {
    let mut b = TreeBuilder {
        base_dir,
        jpeg,
        cache: HashMap::new(),
        notes: Vec::new(),
        digests: Vec::new(),
    };
    let node = b.node(v, 0)?;
    Ok(BuiltTree {
        node: node.folded(),
        notes: b.notes,
        digests: b.digests,
    })
}

struct TreeBuilder<'a> {
    base_dir: Option<&'a Path>,
    jpeg: Option<ImageDecoder<'a>>,
    /// One decode per (image, decode) pair: a mask used twice decodes once.
    cache: HashMap<(String, Decode), Result<Arc<ImageGrid>, String>>,
    notes: Vec<String>,
    digests: Vec<(String, String)>,
}

impl TreeBuilder<'_> {
    fn node(&mut self, v: &Value, depth: usize) -> Result<TexNode, String> {
        if depth > MAX_TREE_DEPTH {
            return Err(format!(
                "a texture expression is deeper than {MAX_TREE_DEPTH} levels"
            ));
        }
        match v {
            Value::Number(n) => {
                let c = n
                    .as_f64()
                    .ok_or("a texture constant is not a finite number")?;
                Ok(TexNode::Const([c; 3]))
            }
            Value::Array(a) => {
                let c: Option<Vec<f64>> = a.iter().map(Value::as_f64).collect();
                match c.as_deref() {
                    Some([r, g, b]) => Ok(TexNode::Const([*r, *g, *b])),
                    _ => Err("a texture constant array must hold exactly 3 numbers".into()),
                }
            }
            Value::Object(o) => match o.get("$").and_then(Value::as_str) {
                Some("TextureDef") => self.leaf(v),
                Some("TexOp") => {
                    let op = o.get("op").and_then(Value::as_str).unwrap_or("");
                    let args = o.get("args").and_then(Value::as_array);
                    let arity = match op {
                        "mix" | "smoothstep" | "clamp" | "remap" => 3,
                        "mul" | "add" | "sub" | "phase" => 2,
                        _ => return Err(format!("unknown texture operation `{op}`")),
                    };
                    let a = match args {
                        Some(a) if a.len() == arity => a,
                        _ => {
                            return Err(format!(
                                "the texture operation `{op}` takes {arity} arguments"
                            ))
                        }
                    };
                    let mut kid = |i: usize| self.node(&a[i], depth + 1).map(Box::new);
                    match op {
                        "mix" => Ok(TexNode::Mix(kid(0)?, kid(1)?, kid(2)?)),
                        "mul" => Ok(TexNode::Mul(kid(0)?, kid(1)?)),
                        "add" => Ok(TexNode::Add(kid(0)?, kid(1)?)),
                        "sub" => Ok(TexNode::Sub(kid(0)?, kid(1)?)),
                        "phase" => {
                            let leaf = kid(0)?;
                            if !matches!(*leaf, TexNode::Leaf(_)) {
                                return Err(
                                    "the texture operation `phase` moves a pattern leaf".into()
                                );
                            }
                            Ok(TexNode::Phase(leaf, kid(1)?))
                        }
                        _ => {
                            let t = kid(0)?;
                            let num = |v: &Value| {
                                v.as_f64().ok_or_else(|| {
                                    format!("the bounds of the texture operation `{op}` must be numbers")
                                })
                            };
                            let (lo, hi) = (num(&a[1])?, num(&a[2])?);
                            match op {
                                "smoothstep" if lo == hi => {
                                    Err("the texture operation `smoothstep` needs lo ≠ hi".into())
                                }
                                "smoothstep" => Ok(TexNode::Smoothstep(t, lo, hi)),
                                "clamp" => Ok(TexNode::Clamp(t, lo, hi)),
                                _ => Ok(TexNode::Remap(t, lo, hi)),
                            }
                        }
                    }
                }
                other => Err(format!(
                    "a texture expression node has the unknown tag `{}`",
                    other.unwrap_or("")
                )),
            },
            _ => Err("a texture expression must be a number, a 3-array or a node".into()),
        }
    }

    fn leaf(&mut self, t: &Value) -> Result<TexNode, String> {
        let image = t
            .get("image")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty());
        let Some(image) = image else {
            return region_spec_from_def(t, true)
                .map(TexNode::Leaf)
                .ok_or_else(|| "a texture leaf has no pattern".to_string());
        };
        let decode = match t.get("decode").and_then(Value::as_str) {
            None | Some("srgb") => Decode::Srgb,
            Some("linear") => Decode::Linear,
            Some(o) => return Err(format!("an image decode must be srgb or linear, not `{o}`")),
        };
        let filter = match t.get("filter").and_then(Value::as_str) {
            None | Some("linear") => Filter::Linear,
            Some("nearest") => Filter::Nearest,
            Some(o) => {
                return Err(format!(
                    "an image filter must be linear or nearest, not `{o}`"
                ))
            }
        };
        let (base_dir, jpeg) = (self.base_dir, self.jpeg);
        let digests = &mut self.digests;
        let entry = self
            .cache
            .entry((image.to_string(), decode))
            .or_insert_with(|| {
                let read = embedded_image(image, base_dir);
                if let Some((bytes, _)) = &read {
                    if !image.starts_with("data:") && !digests.iter().any(|(p, _)| p == image) {
                        let hex: String = crate::hash::sha256(bytes)
                            .iter()
                            .map(|b| format!("{b:02x}"))
                            .collect();
                        digests.push((image.to_string(), format!("sha256:{hex}")));
                    }
                }
                match read {
                    None => Err("the file is missing or is not a PNG".to_string()),
                    Some((bytes, "image/jpeg")) => match jpeg {
                        Some(dec) => {
                            dec(&bytes).map(|d| Arc::new(ImageGrid::from_decoded(d, decode)))
                        }
                        None => Err("JPEG".to_string()),
                    },
                    Some((bytes, _)) => ImageGrid::from_png(&bytes, decode).map(Arc::new),
                }
            });
        match entry {
            Ok(grid) => Ok(TexNode::Image(grid.clone(), filter)),
            Err(e) if e.as_str() == "JPEG" => {
                Err("a JPEG image inside a composed texture is not supported yet; use a PNG".into())
            }
            Err(e) => {
                self.notes.push(image_failure(image, e));
                region_spec_from_def(t, false)
                    .map(TexNode::Leaf)
                    .ok_or_else(|| "a texture leaf has no pattern".to_string())
            }
        }
    }
}

/// True for a `TexOp` wire node: a composed texture, as opposed to one leaf.
pub fn is_tree(v: &Value) -> bool {
    v.get("$").and_then(Value::as_str) == Some("TexOp")
}

/// Every `TextureDef` leaf of a channel value, in argument order. A leaf alone
/// gives itself; a number or a 3-array gives nothing. The walk stops at
/// [`MAX_TREE_DEPTH`], as the builder does.
pub fn tree_leaves(v: &Value) -> Vec<&Value> {
    fn walk<'a>(v: &'a Value, depth: usize, out: &mut Vec<&'a Value>) {
        if depth > MAX_TREE_DEPTH {
            return;
        }
        match v.get("$").and_then(Value::as_str) {
            Some("TextureDef") => out.push(v),
            Some("TexOp") => {
                for a in v
                    .get("args")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                {
                    walk(a, depth + 1, out);
                }
            }
            _ => {}
        }
    }
    let mut out = Vec::new();
    walk(v, 0, &mut out);
    out
}

/// The SOLID view of a surface sample: the texture-space point `p` and the
/// texture-space bounding box (`lo` + `span`) of its part.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SolidAt {
    pub p: [f64; 3],
    pub lo: [f64; 3],
    pub span: [f64; 3],
    /// The outward unit normal of the face in texture space ([`face_normal`]), or zero for
    /// a sample with no face.
    pub n: [f64; 3],
}

/// The views of one surface sample that a tree reads (composed-surface-
/// appearance plan §4). `aitna/texfield.py::Sample` is the twin.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sample {
    /// The image coordinate: column `uv[0]·W`, row `uv[1]·H` from the top of
    /// the file.
    pub uv: [f64; 2],
    /// The coordinate of the 2-D reading of a procedural leaf.
    pub puv: [f64; 2],
    /// The SOLID reading of a procedural leaf, or `None` for the 2-D reading.
    pub solid: Option<SolidAt>,
}

/// The value of a texture expression at the region coordinate `(x, y)`, as
/// linear RGB: every leaf takes the 2-D reading, and an image reads `(x, y)`.
/// Only `smoothstep` and `clamp` bound a value; `mix`, the ring operations and
/// `remap` do not clamp.
pub fn sample_node(n: &TexNode, x: f64, y: f64) -> [f64; 3] {
    sample_node_at(
        n,
        &Sample {
            uv: [x, y],
            puv: [x, y],
            solid: None,
        },
    )
}

#[cfg(test)]
pub(crate) fn sample(spec: &TexSpec, x: f64, y: f64) -> [f64; 3] {
    sample_phased(spec, x, y, 0.0)
}

#[cfg(test)]
pub(crate) fn sample3(spec: &TexSpec, q: [f64; 3]) -> [f64; 3] {
    sample3_phased(spec, q, 0.0)
}

/// A leaf at one surface sample, with its bands moved by `phase`.
fn leaf_at(spec: &TexSpec, s: &Sample, phase: f64) -> [f64; 3] {
    match &s.solid {
        Some(at) => {
            let q = solid_coord(spec, at.p, at.lo, at.span);
            sample3_phased(spec, on_flat_face(spec, q, at.n), phase)
        }
        None => sample_phased(spec, s.puv[0], s.puv[1], phase),
    }
}

/// The value of a texture expression at one surface sample `s`, as linear
/// RGB. A procedural leaf takes the SOLID reading when `s.solid` is set, else
/// the 2-D reading at `s.puv`; an image leaf reads `s.uv`.
pub fn sample_node_at(n: &TexNode, s: &Sample) -> [f64; 3] {
    let zip = |a: &TexNode, b: &TexNode, f: fn(f64, f64) -> f64| {
        let (a, b) = (sample_node_at(a, s), sample_node_at(b, s));
        [f(a[0], b[0]), f(a[1], b[1]), f(a[2], b[2])]
    };
    match n {
        TexNode::Const(c) => *c,
        TexNode::Leaf(spec) => leaf_at(spec, s, 0.0),
        TexNode::Phase(leaf, by) => match &**leaf {
            TexNode::Leaf(spec) => leaf_at(spec, s, luminance(sample_node_at(by, s))),
            other => sample_node_at(other, s),
        },
        TexNode::Image(grid, filter) => grid.sample(*filter, s.uv[0], s.uv[1]),
        TexNode::Mix(a, b, m) => {
            let (a, b) = (sample_node_at(a, s), sample_node_at(b, s));
            let l = luminance(sample_node_at(m, s));
            mix3(a, b, l)
        }
        TexNode::Mul(a, b) => zip(a, b, |p, q| p * q),
        TexNode::Add(a, b) => zip(a, b, |p, q| p + q),
        TexNode::Sub(a, b) => zip(a, b, |p, q| p - q),
        TexNode::Smoothstep(t, lo, hi) => {
            let u = ((luminance(sample_node_at(t, s)) - lo) / (hi - lo)).clamp(0.0, 1.0);
            [u * u * (3.0 - 2.0 * u); 3]
        }
        // `min(max(v, lo), hi)`, Blender's Clamp MINMAX: defined for `lo > hi`
        // (it gives `hi`), where `f64::clamp` would panic.
        #[allow(clippy::manual_clamp)]
        TexNode::Clamp(t, lo, hi) => [luminance(sample_node_at(t, s)).max(*lo).min(*hi); 3],
        TexNode::Remap(t, lo, hi) => {
            let c = sample_node_at(t, s);
            [
                lo + (hi - lo) * c[0],
                lo + (hi - lo) * c[1],
                lo + (hi - lo) * c[2],
            ]
        }
    }
}

/// Bake one unit cell of a texture, a lone leaf or a whole tree.
pub fn bake_node(node: &TexNode, px: u32, color: bool) -> Image {
    bake_with(px, color, |x, y| sample_node(node, x, y))
}

/// The packed metallic-roughness cell of two textures: G is the roughness and
/// B the metallic, each the luminance `L` of its tree's triple. A channel with no tree writes 1.0.
pub fn bake_mr_nodes(rough: Option<&TexNode>, metal: Option<&TexNode>, px: u32) -> Image {
    let r = rough.map(|n| move |x: f64, y: f64| sample_node(n, x, y));
    let m = metal.map(|n| move |x: f64, y: f64| sample_node(n, x, y));
    bake_mr_with(r, m, px)
}

// ---------------------------------------------------------------------------
// the TILE a glTF sampler repeats
// ---------------------------------------------------------------------------
//
// A glTF texture coordinate runs DOWN the image, and the GLB writer stores
// `v_gltf = 1 − v` for a region coordinate `v` that runs up (an image leaf then
// shows its top row at the top of the region, as in Blender). So raster row `j`
// is the region row `v = 1 − (j + ½)/px`. An image leaf reads the file row
// `1 − v`, which is row `j` itself. A procedural leaf reads `(u, v)`. The bakes
// above write row `j` at `y = (j + ½)/px` for both, so a GLB that embeds them
// shows a procedural leaf at `(u, 1 − v)`: the mirror RESEARCH records. These
// TILE bakes are the ones the writer embeds.

/// The sample of a tile texel at `(x, y)`: the image coordinate `(x, y)` and
/// the procedural coordinate `(x, 1 − y)`.
fn tile_sample(x: f64, y: f64) -> Sample {
    Sample {
        uv: [x, y],
        puv: [x, 1.0 - y],
        solid: None,
    }
}

/// The tile of a texture: [`bake_node`] with each procedural leaf at
/// `v = 1 − (j + ½)/px` and each image leaf at its own row.
pub fn bake_node_tile(node: &TexNode, px: u32, color: bool) -> Image {
    bake_with(px, color, |x, y| sample_node_at(node, &tile_sample(x, y)))
}

/// The packed metallic-roughness tile of two trees ([`bake_mr_nodes`]).
pub fn bake_mr_nodes_tile(rough: Option<&TexNode>, metal: Option<&TexNode>, px: u32) -> Image {
    let r = rough.map(|n| move |x: f64, y: f64| sample_node_at(n, &tile_sample(x, y)));
    let m = metal.map(|n| move |x: f64, y: f64| sample_node_at(n, &tile_sample(x, y)));
    bake_mr_with(r, m, px)
}

/// The normal-map tile of a height texture. The height `h(u, v)` is read at
/// `v = 1 − (j + ½)/px`, and the bitangent is `+v`, up the image, as a glTF importer builds it. `unit_m` is the length in metres of one unit of
/// the tile coordinate, so the slope is per metre ([`BUMP_RELIEF_M`]).
pub fn bake_normal_tile(node: &TexNode, px: u32, unit_m: f64) -> Image {
    let mut rgb = Vec::with_capacity((px * px * 3) as usize);
    let eps = 0.5 / px as f64;
    let height = |u: f64, v: f64| {
        let s = Sample {
            uv: [u, 1.0 - v],
            puv: [u, v],
            solid: None,
        };
        luminance(sample_node_at(node, &s))
    };
    for j in 0..px {
        for i in 0..px {
            let u = (i as f64 + 0.5) / px as f64;
            let v = 1.0 - (j as f64 + 0.5) / px as f64;
            let dh_du = (height(u + eps, v) - height(u - eps, v)) / (2.0 * eps);
            let dh_dv = (height(u, v + eps) - height(u, v - eps)) / (2.0 * eps);
            rgb.extend_from_slice(&normal_rgb(
                slope_of(dh_du, unit_m),
                slope_of(dh_dv, unit_m),
            ));
        }
    }
    Image { w: px, h: px, rgb }
}

/// The relief of a `normal:` texture, in metres per unit of its height. The
/// height of a `normal:` leaf is its [`luminance`], so a leaf with
/// `range: (0, 1)` has a relief of this many metres from the lowest point to
/// the highest. The slope of the surface is this value times the gradient of
/// the height per metre. It depends on neither the size of the part nor a bake
/// resolution. `aitna/texfield.py::BUMP_RELIEF_M` is the twin, and the Blender
/// reference sets the Bump node `Distance` to it.
pub const BUMP_RELIEF_M: f64 = 0.002;

/// The surface slope (rise over run, no unit) of a height gradient `dh` per
/// unit of a coordinate that is `unit_m` metres long.
pub fn slope_of(dh: f64, unit_m: f64) -> f64 {
    BUMP_RELIEF_M * dh / unit_m.max(1e-9)
}

/// One glTF tangent-space normal from the two slopes of the surface along the
/// tangent and the bitangent. glTF encodes the unit normal into [0, 1] RGB; a
/// flat point is (128, 128, 255).
pub fn normal_rgb(slope_u: f64, slope_v: f64) -> [u8; 3] {
    let length = (slope_u * slope_u + slope_v * slope_v + 1.0).sqrt();
    [-slope_u / length, -slope_v / length, 1.0 / length].map(|value| linear8(value * 0.5 + 0.5))
}

/// Convert a height texture to a glTF tangent-space normal texture. The height
/// is the [`luminance`] of the texture, and the gradient is
/// a central difference per UV unit of `unit_m` metres, so the result does not
/// depend on `px`. Row 0 is `v = 0`, so `v` runs DOWN the image, and glTF's green
/// axis points up it: the slope along the bitangent is `-dh/dv`.
pub fn bake_normal(node: &TexNode, px: u32, unit_m: f64) -> Image {
    let mut rgb = Vec::with_capacity((px * px * 3) as usize);
    let eps = 0.5 / px as f64;
    let height = |u: f64, v: f64| luminance(sample_node(node, u, v));
    for y in 0..px {
        for x in 0..px {
            let u = (x as f64 + 0.5) / px as f64;
            let v = (y as f64 + 0.5) / px as f64;
            let dh_du = (height(u + eps, v) - height(u - eps, v)) / (2.0 * eps);
            let dh_dv = (height(u, v + eps) - height(u, v - eps)) / (2.0 * eps);
            rgb.extend_from_slice(&normal_rgb(
                slope_of(dh_du, unit_m),
                slope_of(-dh_dv, unit_m),
            ));
        }
    }
    Image { w: px, h: px, rgb }
}

// ---------------------------------------------------------------------------
// the 1-D STRIP: a fine `wave` grain that an atlas cannot resolve
// ---------------------------------------------------------------------------
//
// An atlas holds a fixed number of texels over the whole part. A `wave` with a
// `pitch:` of 1.5 mm on a 0.4 m panel needs 48 texels per band, which is more
// than 12 000 texels across the panel, so the atlas gets about 5 texels per
// band and the grain bakes soft. A `wave` is a function of ONE coordinate: the
// local `z` of the solid reading, which is object `X` (`sample3`). The value at
// a surface point is `F(t)` with `t = x · scale · WAVE_CYCLES` and `F` of period
// 1. So one row of `STRIP_PX` texels holds every point of every surface, and
// the writer needs one texture coordinate per corner, `u = t`. The coordinate
// is an affine function of the position, so the rasterizer interpolates it
// without error inside a triangle, and the sampler repeats the row.
//
// The coordinate `v` makes the tangent frame well defined. It runs along the
// direction in the face that is perpendicular to `X`, at the same scale, and
// the rows of the strip are equal, so `v` changes no value.

/// The texels along one period of a strip. A period holds one wave band, so 128
/// texels give a smooth band and a slope that the 8-bit normal map holds.
pub const STRIP_PX: u32 = 128;

/// The largest number of texels along a strip that holds several waves.
pub const STRIP_MAX_PX: u32 = 4096;

/// The rows of a strip of `px` texels. All rows are equal, so a long strip has few.
fn strip_rows(px: u32) -> u32 {
    if px == STRIP_PX {
        px
    } else {
        4
    }
}

/// The sub-samples along `t` for each texel of a strip.
pub const STRIP_SUBSAMPLES: u32 = 4;

impl TexNode {
    /// The repeat count of a tree that a strip can hold, or `None`
    /// ([`TexNode::strip_layout`]).
    pub fn strip_scale(&self) -> Option<f64> {
        self.strip_layout().map(|(scale, _)| scale)
    }

    /// The repeat count of the strip that holds this tree, and its texels, or `None`.
    ///
    /// A tree qualifies when it has a procedural leaf, every leaf is a `wave` with a
    /// `pitch:` in the default frame, and it has no image leaf and no `phase`. The operations of the tree act point by
    /// point, so the tree is then a function of `X` alone. One period of the strip is
    /// the shortest length that holds a whole number of repeats of EACH wave. A strip
    /// has at most [`STRIP_MAX_PX`] texels and at least 4 for one repeat of the finest
    /// wave, so pitches with no short common period have no strip.
    pub fn strip_layout(&self) -> Option<(f64, u32)> {
        fn walk(n: &TexNode, scales: &mut Vec<f64>) -> bool {
            match n {
                TexNode::Const(_) => true,
                TexNode::Image(..) | TexNode::Phase(..) => false,
                TexNode::Leaf(s) => {
                    scales.push(s.scale);
                    s.kind == Kind::Wave && s.metric && s.axes().is_none()
                }
                _ => n.children().into_iter().all(|c| walk(c, scales)),
            }
        }
        let mut scales = Vec::new();
        if !walk(self, &mut scales) || scales.is_empty() {
            return None;
        }
        let low = scales.iter().copied().fold(f64::INFINITY, f64::min);
        let high = scales.iter().copied().fold(0.0, f64::max);
        for k in 1..=STRIP_MAX_PX / 4 {
            let base = low / f64::from(k);
            let repeats = high / base;
            if repeats * 4.0 > f64::from(STRIP_MAX_PX) {
                return None;
            }
            let whole = |s: &f64| (s / base - (s / base).round()).abs() < 1e-6;
            if scales.iter().all(whole) {
                let repeats = repeats.round() as u32;
                let px = if repeats == 1 {
                    STRIP_PX
                } else {
                    (repeats * 8).next_power_of_two()
                };
                return Some((base, px.clamp(STRIP_PX, STRIP_MAX_PX)));
            }
        }
        None
    }
}

/// The length in metres of one strip period for the repeat count `scale`.
pub fn strip_period_m(scale: f64) -> f64 {
    1.0 / (scale * WAVE_CYCLES)
}

/// The tree of a strip at the strip coordinate `t`: the point of `X`-position
/// `t / (scale · WAVE_CYCLES)` metres.
fn strip_eval(node: &TexNode, scale: f64, t: f64) -> [f64; 3] {
    sample_node_at(
        node,
        &Sample {
            uv: [0.0, 0.0],
            puv: [0.0, 0.0],
            solid: Some(SolidAt {
                p: [strip_period_m(scale) * t, 0.0, 0.0],
                lo: [0.0; 3],
                span: [1.0; 3],
                n: [0.0; 3],
            }),
        },
    )
}

/// A strip raster: `px` texels along `t`, all rows equal, from `f(t)`
/// averaged over [`STRIP_SUBSAMPLES`] sub-samples. A colour slot writes sRGB.
fn bake_strip_with(px: u32, color: bool, f: impl Fn(f64) -> [f64; 3]) -> Image {
    let n = px as usize;
    let mut row = Vec::with_capacity(n * 3);
    for i in 0..n {
        let mut acc = [0.0f64; 3];
        for s in 0..STRIP_SUBSAMPLES {
            let t = (i as f64 + (f64::from(s) + 0.5) / f64::from(STRIP_SUBSAMPLES)) / n as f64;
            let c = f(t);
            for k in 0..3 {
                acc[k] += c[k];
            }
        }
        for c in acc {
            let v = c / f64::from(STRIP_SUBSAMPLES);
            row.push(if color { srgb(v) } else { linear8(v) });
        }
    }
    let mut rgb = Vec::with_capacity(n * strip_rows(px) as usize * 3);
    for _ in 0..strip_rows(px) {
        rgb.extend_from_slice(&row);
    }
    Image {
        w: px,
        h: strip_rows(px),
        rgb,
    }
}

/// The strip of a colour or scalar tree (see [`TexNode::strip_scale`]).
pub fn bake_strip(node: &TexNode, scale: f64, color: bool) -> Image {
    let px = node.strip_layout().map_or(STRIP_PX, |l| l.1);
    bake_strip_with(px, color, |t| strip_eval(node, scale, t))
}

/// The strip of the packed metallic-roughness texture: G is the luminance of
/// `rough`, B the luminance of `metal`, and a channel with no tree writes 1.0.
pub fn bake_strip_mr(rough: Option<&TexNode>, metal: Option<&TexNode>, scale: f64) -> Image {
    let l = |n: Option<&TexNode>, t: f64| n.map_or(1.0, |n| luminance(strip_eval(n, scale, t)));
    let px = [rough, metal]
        .into_iter()
        .flatten()
        .filter_map(TexNode::strip_layout)
        .map(|l| l.1)
        .max()
        .unwrap_or(STRIP_PX);
    bake_strip_with(px, false, |t| [0.0, l(rough, t), l(metal, t)])
}

/// The normal-map strip of a height tree. The tangent is `+u`, which is `+X`
/// along the strip; the slope across the strip is zero. The slope along `u` is
/// per metre of `X`: the central difference of the height over ½ texel each
/// way, divided by the length of that span in metres ([`BUMP_RELIEF_M`]).
pub fn bake_strip_normal(node: &TexNode, scale: f64) -> Image {
    let px = node.strip_layout().map_or(STRIP_PX, |l| l.1);
    let n = px as usize;
    let e = 0.5 / n as f64;
    let m = strip_period_m(scale);
    let h = |t: f64| luminance(strip_eval(node, scale, t));
    let mut row = Vec::with_capacity(n * 3);
    for i in 0..n {
        let t = (i as f64 + 0.5) / n as f64;
        let dh = (h(t + e) - h(t - e)) / (2.0 * e);
        row.extend_from_slice(&normal_rgb(slope_of(dh, m), 0.0));
    }
    let mut rgb = Vec::with_capacity(n * strip_rows(px) as usize * 3);
    for _ in 0..strip_rows(px) {
        rgb.extend_from_slice(&row);
    }
    Image {
        w: px,
        h: strip_rows(px),
        rgb,
    }
}

/// The direction in a face, perpendicular to `X`, that the strip's `v` runs
/// along: the unit vector `n × X`, or `Y` for a face whose normal is `±X`.
pub fn strip_dir(n: [f64; 3]) -> [f64; 3] {
    let (cy, cz) = (n[2], -n[1]);
    let len = (cy * cy + cz * cz).sqrt();
    if len > 1e-9 * (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt().max(1e-300) {
        [0.0, cy / len, cz / len]
    } else {
        [0.0, 1.0, 0.0]
    }
}

/// The strip coordinate `(u, v)` of a texture-space point `p` on a face with
/// the `v` direction `dir` ([`strip_dir`]), for the repeat count `scale`.
pub fn strip_uv(p: [f64; 3], dir: [f64; 3], scale: f64) -> [f64; 2] {
    let k = scale * WAVE_CYCLES;
    [
        p[0] * k,
        (p[0] * dir[0] + p[1] * dir[1] + p[2] * dir[2]) * k,
    ]
}

// ---------------------------------------------------------------------------
// the travelling emissive trace
// ---------------------------------------------------------------------------

/// The `flow:` trace, frozen at its authored position.
///
/// `_ensure_flow_nodes` scales Emission Strength by
/// `ambient + (1 − ambient)·band`, where `band` is a pulse of half-width
/// `flow_width / 2` centred on `flow` and wrapped at `U = 1`. glTF core carries
/// no material animation, so the GLB takes the SNAPSHOT: the same profile as an
/// `emissiveTexture` along U, with `extras.aitna_flow` recording that the band
/// travels and at what width. A viewer shows the trace where the author put it;
/// a runtime that reads the extras scrolls it.
pub fn bake_flow(flow: f64, width: f64, px: u32) -> Image {
    const AMBIENT: f64 = 0.15;
    let hw = (width / 2.0).max(1e-4);
    let mut rgb = Vec::with_capacity((px * px * 3) as usize);
    let mut row: Vec<u8> = Vec::with_capacity((px * 3) as usize);
    for i in 0..px {
        let u = (i as f64 + 0.5) / px as f64;
        let a = (u - flow).rem_euclid(1.0);
        let d = a.min(1.0 - a);
        let band = (1.0 - d / hw).clamp(0.0, 1.0);
        // The emissive texture MULTIPLIES the emissive factor, and glTF reads it
        // as sRGB, so the profile takes the colour transfer function.
        let v = srgb(AMBIENT + (1.0 - AMBIENT) * band);
        row.extend_from_slice(&[v, v, v]);
    }
    for _ in 0..px {
        rgb.extend_from_slice(&row);
    }
    Image { w: px, h: px, rgb }
}

#[cfg(test)]
mod tests {
    #[test]
    fn flat_normal_is_encoded_as_gl_tf_tangent_up() {
        let mut s = spec("gradient", 1.0);
        s.base = [0.5; 3];
        s.accent = [0.5; 3];
        s.two_tone = true;
        let map = super::bake_normal(&s.clone().into(), 8, 1.0);
        assert_eq!(&map.rgb[0..3], &[128, 128, 255]);
    }

    /// The jump of the tile between two points that straddle its edge, against
    /// the largest jump of the same gap inside the cell.
    fn seam(s: &TexSpec) -> (f64, f64) {
        let d = 2.0f64.powi(-12);
        let (mut across, mut inside) = (0.0f64, 0.0f64);
        for k in 0..193 {
            let t = (f64::from(k) + 0.37) / 193.0;
            let lum = |x: f64, y: f64| luminance(sample(s, x, y));
            across = across
                .max((lum(1.0 - d, t) - lum(d, t)).abs())
                .max((lum(t, 1.0 - d) - lum(t, d)).abs());
            let x = 0.05 + 0.9 * t;
            inside = inside
                .max((lum(x - d, t) - lum(x + d, t)).abs())
                .max((lum(t, x - d) - lum(t, x + d)).abs());
        }
        (across, inside)
    }

    #[test]
    fn a_chart_tile_repeats_with_no_seam() {
        // Without `for_chart` the random kinds and the wave show a seam at the
        // edge of the tile. With it the jump across the edge is no larger than
        // a small multiple of the largest jump inside the cell.
        let mut raw_seams = 0;
        for (pat, scale) in [
            ("noise", 8.0),
            ("noise", 7.4),
            ("voronoi", 7.0),
            ("voronoi", 10.6),
            ("dots", 6.4),
            ("dots", 3.5),
            ("wave", 3.0),
            ("wave", 4.6),
        ] {
            let raw = spec(pat, scale);
            let (a, i) = seam(&raw);
            if a > 4.0 * i + 1e-9 {
                raw_seams += 1;
            }
            let (a, i) = seam(&raw.for_chart());
            assert!(a <= 4.0 * i + 1e-9, "{pat} {scale}: across {a}, inside {i}");
        }
        assert!(
            raw_seams >= 6,
            "the test must see the raw seams: {raw_seams}"
        );
    }

    #[test]
    fn for_chart_gives_the_kernel_a_whole_period() {
        let n = spec("noise", 7.4).for_chart();
        assert_eq!((n.scale, n.period), (7.0, 7));
        let v = spec("voronoi", 0.2).for_chart();
        assert_eq!((v.scale, v.period), (1.0, 1));
        let w = spec("wave", 4.6).for_chart();
        assert!((w.scale * WAVE_CYCLES - 5.0).abs() < 1e-12, "{}", w.scale);
        // the author's own count stays
        assert_eq!(spec("checker", 7.0).for_chart().scale, 7.0);
        assert_eq!(spec("grid", 5.5).for_chart().scale, 5.5);
        // a `pitch:` leaf keeps its metric period
        let p = spec_from_def(
            &json!({"pattern": "noise", "pitch": 0.07, "colours": []}),
            false,
        )
        .unwrap();
        let q = p.clone().for_chart();
        assert_eq!((q.scale, q.period), (p.scale, p.period));
    }

    #[test]
    fn the_normal_slope_is_per_metre() {
        // One height ramp over one UV unit. The same ramp over a shorter unit
        // rises faster per metre, so its slope is larger.
        let s = spec("gradient", 1.0);
        let at = |unit_m: f64| {
            let m = bake_normal(&s.clone().into(), 64, unit_m);
            let i = (32 * 64 + 16) * 3;
            (i32::from(m.rgb[i]) - 128).abs()
        };
        let (big, small) = (at(0.05), at(0.005));
        assert!(small > 5 * big.max(1), "{small} vs {big}");
        let flat = bake_normal(&s.clone().into(), 64, 1.0);
        assert!((i32::from(flat.rgb[(32 * 64 + 16) * 3]) - 128).abs() <= 1);
    }

    fn wave_tree(pitch: f64) -> TexNode {
        let leaf = spec_from_def_in(
            &json!({"pattern": "wave", "pitch": pitch, "colours": []}),
            false,
            false,
        )
        .unwrap();
        TexNode::Leaf(leaf)
    }

    #[test]
    fn a_strip_holds_the_wave_at_every_surface_point() {
        let node = wave_tree(0.0015);
        let scale = node.strip_scale().expect("a pitch wave is a strip");
        let img = bake_strip(&node, scale, false);
        let TexNode::Leaf(spec) = &node else {
            unreachable!()
        };
        // the strip texel under the coordinate of a surface point holds the
        // solid value there, up to the width of a texel
        for x in [0.0, 0.1234, -0.0771, 0.33333] {
            let p = [x, 0.07, -0.2];
            let want = luminance(sample3(spec, solid_coord(spec, p, [0.0; 3], [1.0; 3])));
            let uv = strip_uv(p, strip_dir([0.0, 1.0, 0.0]), scale);
            let t = uv[0].rem_euclid(1.0);
            let i = ((t * f64::from(STRIP_PX)) as usize).min(STRIP_PX as usize - 1);
            let got = f64::from(img.rgb[i * 3 + 1]) / 255.0;
            assert!(
                (got - want).abs() < 0.03,
                "x {x}: strip {got}, solid {want}"
            );
        }
    }

    #[test]
    fn only_a_pitch_wave_tree_is_a_strip() {
        assert!(wave_tree(0.01).strip_scale().is_some());
        let scale_wave = TexNode::Leaf(spec("wave", 6.0));
        assert!(
            scale_wave.strip_scale().is_none(),
            "a scale: leaf reads the box of the part"
        );
        let noise = spec_from_def_in(
            &json!({"pattern": "noise", "pitch": 0.01, "colours": []}),
            false,
            false,
        )
        .unwrap();
        assert!(TexNode::Leaf(noise).strip_scale().is_none());
        let two = TexNode::Mix(
            Box::new(wave_tree(0.01)),
            Box::new(wave_tree(0.02)),
            Box::new(TexNode::Const([0.5; 3])),
        );
        let (scale, px) = two
            .strip_layout()
            .expect("0.01 and 0.02 have the period 0.02");
        assert_eq!((scale, px), (wave_tree(0.02).strip_scale().unwrap(), 128));
        let mix = |a: f64, b: f64| {
            let half = Box::new(TexNode::Const([0.5; 3]));
            TexNode::Mix(Box::new(wave_tree(a)), Box::new(wave_tree(b)), half)
        };
        // 0.2 m holds 953 repeats of the first and 77 of the second
        assert_eq!(
            mix(0.2 / 953.0, 0.2 / 77.0).strip_layout().map(|l| l.1),
            Some(4096)
        );
        assert!(
            mix(0.0007, 0.00039117).strip_scale().is_none(),
            "no short common period"
        );
    }

    #[test]
    fn the_strip_normal_slope_is_per_metre_of_x() {
        // The steepest texel of the strip holds the steepest slope of `band`
        // (1.5 per period), times the relief, per metre of X.
        let node = wave_tree(0.0015);
        let scale = node.strip_scale().unwrap();
        let img = bake_strip_normal(&node, scale);
        let steepest = (0..STRIP_PX as usize)
            .map(|i| (i32::from(img.rgb[i * 3]) - 128).abs())
            .max()
            .unwrap();
        let slope = BUMP_RELIEF_M * 1.5 / strip_period_m(scale);
        let want = (slope / (1.0 + slope * slope).sqrt() * 127.5).round() as i32;
        assert!((steepest - want).abs() <= 4, "{steepest} vs {want}");
    }

    #[test]
    fn the_normal_slope_does_not_depend_on_the_bake_resolution() {
        // A linear ramp has one slope everywhere. Away from the clamp at the
        // ramp's ends, every resolution must encode the same normal.
        let s = spec("gradient", 1.0);
        let centre = |px: u32| {
            let map = super::bake_normal(&s.clone().into(), px, 0.01);
            let i = ((px / 2) * px + px / 4) as usize * 3;
            [map.rgb[i], map.rgb[i + 1], map.rgb[i + 2]]
        };
        let at_256 = centre(256);
        assert_ne!(at_256, [128, 128, 255], "the ramp must tilt the normal");
        for px in [64, 512, 1024] {
            let at = centre(px);
            for k in 0..3 {
                assert!(
                    (at[k] as i32 - at_256[k] as i32).abs() <= 1,
                    "{px} px: {at:?} vs 256 px: {at_256:?}"
                );
            }
        }
    }

    #[test]
    fn luminance_reads_grey_as_itself() {
        assert!((super::luminance([0.3; 3]) - 0.3).abs() < 1e-12);
        assert!(super::luminance([0.0, 1.0, 0.0]) > super::luminance([0.0, 0.0, 1.0]));
    }

    #[test]
    fn resolution_tracks_pattern_frequency_without_exploding() {
        use super::*;
        let mut s = spec("noise", 1.0);
        assert_eq!(auto_resolution(&s), 256);
        s.scale = 12.0;
        assert_eq!(auto_resolution(&s), 1024);
        s.scale = 85.0; // 1024 still holds 12 texels of each repeat
        assert_eq!(auto_resolution(&s), 1024);
        s.scale = 100.0;
        assert_eq!(auto_resolution(&s), 2048);
        s.scale = 1000.0;
        assert_eq!(auto_resolution(&s), FINE_MAX_ROWS);
        s.kind = Kind::Dots;
        s.scale = 60.0; // an edge needs more texels than a smooth field
        assert_eq!(auto_resolution(&s), 2048);
        s.kind = Kind::Checker;
        s.scale = 5.0;
        assert_eq!(auto_resolution(&s), 256);
    }

    use super::*;
    use serde_json::json;

    fn spec(pat: &str, scale: f64) -> TexSpec {
        spec_from_def(
            &json!({"pattern": pat, "scale": scale, "colours": []}),
            false,
        )
        .unwrap()
    }

    #[test]
    fn checker_alternates_on_the_cell_lattice() {
        let s = spec("checker", 4.0);
        // cell (0,0) and (1,1) share parity; (1,0) does not.
        assert_eq!(sample(&s, 0.05, 0.05), s.base);
        assert_eq!(sample(&s, 0.30, 0.05), s.accent);
        assert_eq!(sample(&s, 0.30, 0.30), s.base);
    }

    #[test]
    fn grid_paints_the_mortar_and_leaves_the_tile() {
        let s = spec("grid", 4.0);
        assert_eq!(sample(&s, 0.125, 0.125), s.base, "tile centre");
        assert_eq!(
            sample(&s, 0.001, 0.125),
            s.accent,
            "mortar at the cell edge"
        );
    }

    /// The SOLID reading at the texture-space point `p` of a unit box.
    fn solid(s: &TexSpec, p: [f64; 3]) -> [f64; 3] {
        sample3(s, solid_coord(s, p, [0.0; 3], [1.0; 3]))
    }

    #[test]
    fn a_solid_wave_varies_along_object_x_only() {
        // the default frame: local z (the normal) is object X.
        let s = spec("wave", 3.0);
        let a = solid(&s, [0.1, 0.2, 0.3]);
        assert_eq!(a, solid(&s, [0.1, 0.9, 0.7]), "no variation along Y or Z");
        assert_ne!(a, solid(&s, [0.4, 0.2, 0.3]), "variation along X");
        // so a face that faces +X shows ONE value, as the cheatsheet says.
        assert_eq!(solid(&s, [1.0, 0.0, 0.0]), solid(&s, [1.0, 1.0, 1.0]));
    }

    #[test]
    fn a_box_face_on_a_lattice_plane_cuts_mid_cell() {
        // `scale: 4` puts every face of the bbox on a lattice plane. With the
        // lattice offset the face reads the middle of a cell, so a point just
        // inside and just outside the face agree.
        for pat in ["checker", "grid", "dots", "voronoi", "noise"] {
            let s = spec(pat, 4.0);
            let on = solid(&s, [0.3, 0.6, 1.0]);
            let near = solid(&s, [0.3, 0.6, 1.0 - 1e-9]);
            for k in 0..3 {
                assert!((on[k] - near[k]).abs() < 1e-6, "{pat}: {on:?} vs {near:?}");
            }
        }
        // and the grid still draws its lines on that face, from the two axes
        // in its plane.
        let g = spec("grid", 4.0);
        let (line, tile) = (
            solid(&g, [0.125, 0.25, 1.0]),
            solid(&g, [0.0625 + 0.125, 0.1875, 1.0]),
        );
        assert_ne!(line, tile);
    }

    #[test]
    fn a_pitch_leaf_reads_metres_and_a_scale_leaf_reads_the_box() {
        let mut p = spec("checker", 1.0);
        p.metric = true;
        p.scale = 1.0 / 0.25; // pitch 0.25
                              // one cell every 0.25 m along object Y (local x), whatever the bbox.
        let at = |y: f64| sample3(&p, solid_coord(&p, [0.0, y, 0.0], [0.0; 3], [9.0; 3]));
        assert_ne!(at(0.1), at(0.3));
        assert_eq!(at(0.1), at(0.6));
        // a `scale: 2` leaf repeats twice across the box, whatever its size.
        let s = spec("checker", 2.0);
        let big = |y: f64| sample3(&s, solid_coord(&s, [0.0, y, 0.0], [0.0; 3], [4.0; 3]));
        let small = |y: f64| sample3(&s, solid_coord(&s, [0.0, y, 0.0], [0.0; 3], [2.0; 3]));
        assert_ne!(big(0.5), big(1.5));
        assert_eq!(
            big(1.5),
            small(0.75),
            "the same place on a box twice the size"
        );
    }

    #[test]
    fn wave_runs_along_x_and_not_along_y() {
        let s = spec("wave", 3.0);
        let a = sample(&s, 0.1, 0.0);
        assert_eq!(a, sample(&s, 0.1, 0.9), "no variation along y");
        assert_ne!(a, sample(&s, 0.4, 0.0), "variation along x");
    }

    #[test]
    fn gradient_sweeps_base_to_accent_and_clamps() {
        let s = spec_from_def(
            &json!({"pattern": "gradient", "scale": 1.0,
                    "colours": [[0.0, 0.0, 0.0], [1.0, 1.0, 1.0]]}),
            false,
        )
        .unwrap();
        assert!(sample(&s, 0.01, 0.5)[0] < 0.05);
        assert!(sample(&s, 0.99, 0.5)[0] > 0.95);
    }

    #[test]
    fn range_remaps_the_output_once() {
        let s = spec_from_def(
            &json!({"pattern": "checker", "scale": 2.0, "colours": [],
                    "range": [0.3, 0.6]}),
            false,
        )
        .unwrap();
        for c in sample(&s, 0.1, 0.1) {
            assert!(
                (0.3..=0.6).contains(&c),
                "every component sits inside range"
            );
        }
    }

    /// R14: on a colourless two-tone pattern, `range:` remaps the RAW field,
    /// so the output spans exactly `lo..hi`, base at `lo` and accent at `hi`.
    /// Before R14 the remap ran after the grey defaults: (0.22, 0.4) gave
    /// 0.355 and 0.2524, a narrower span, inverted.
    #[test]
    fn range_on_a_colourless_pattern_spans_lo_to_hi() {
        let s = spec_from_def(
            &json!({"pattern": "checker", "scale": 2.0, "colours": [],
                    "range": [0.22, 0.4]}),
            false,
        )
        .unwrap();
        // checker at scale 2: (0.1, 0.1) is a base square, (0.6, 0.1) an accent one
        assert_eq!(sample(&s, 0.1, 0.1), [0.22; 3]);
        assert_eq!(sample(&s, 0.6, 0.1), [0.4; 3]);
        // with colours, `range:` still remaps the two-tone output (unchanged)
        let t = spec_from_def(
            &json!({"pattern": "checker", "scale": 2.0,
                    "colours": [[0.0, 0.0, 0.0], [1.0, 1.0, 1.0]], "range": [0.22, 0.4]}),
            false,
        )
        .unwrap();
        assert_eq!(sample(&t, 0.1, 0.1), [0.22; 3]);
        assert_eq!(sample(&t, 0.6, 0.1), [0.4; 3]);
        // with no `range:` the grey defaults stay (0.75, 0.18)
        let u = spec_from_def(&json!({"pattern": "checker", "scale": 2.0}), false).unwrap();
        assert_eq!(sample(&u, 0.1, 0.1), [0.75; 3]);
        assert_eq!(sample(&u, 0.6, 0.1), [0.18; 3]);
    }

    /// `pattern(<kind>, scale: s)` is the colourless leaf with `range: (0, 1)`
    /// (plan §2.7). After R14 that leaf bakes the RAW pattern field `p`: every
    /// component equals the pattern function's own value, with no grey ends.
    #[test]
    fn a_pattern_leaf_bakes_the_raw_field() {
        let leaf = |pat: &str| {
            spec_from_def(
                &json!({"pattern": pat, "scale": 8.0, "colours": [], "range": [0.0, 1.0]}),
                false,
            )
            .unwrap()
        };
        let wave = leaf("wave");
        for (x, y) in [
            (0.0, 0.0),
            (0.013, 0.4),
            (0.21, 0.9),
            (0.5, 0.5),
            (0.77, 0.1),
        ] {
            let raw = 0.5 + 0.5 * libm::sin(x * 8.0 * 20.0 / std::f64::consts::PI);
            for c in sample(&wave, x, y) {
                assert!((c - raw).abs() < 1e-12, "wave at ({x}, {y}): {c} vs {raw}");
            }
        }
        let noise = leaf("noise");
        let gradient = leaf("gradient");
        for (x, y) in [(0.05, 0.05), (0.31, 0.62), (0.9, 0.2)] {
            let n = fbm(x * 8.0, y * 8.0, 0);
            let g = (x * 8.0).clamp(0.0, 1.0);
            for c in sample(&noise, x, y) {
                assert!((c - n).abs() < 1e-12, "noise at ({x}, {y})");
            }
            for c in sample(&gradient, x, y) {
                assert!((c - g).abs() < 1e-12, "gradient at ({x}, {y})");
            }
        }
        // the two-tone patterns span the full 0..1 range, not the grey (0.75, 0.18)
        let checker = leaf("checker");
        let (a, b) = (
            sample(&checker, 0.01, 0.01)[0],
            sample(&checker, 0.14, 0.01)[0],
        );
        assert!(
            a.min(b) == 0.0 && a.max(b) == 1.0,
            "checker spans 0..1: {a} {b}"
        );
    }

    /// `uv:generated` reads the bbox-normalized (x, y) on EVERY face, so a side
    /// face (normal +X) gets a constant u and a v that follows y.
    #[test]
    fn generated_uv_reads_x_and_y_on_every_face() {
        let pos = [
            [1.0, 0.0, 0.0],
            [1.0, 2.0, 0.0],
            [1.0, 2.0, 4.0],
            [0.0, 0.0, 0.0],
        ];
        let uv = generated_uv(&pos, &[[0, 1, 2]]);
        assert_eq!(uv, vec![[1.0, 0.0], [1.0, 1.0], [1.0, 1.0]]);
    }

    /// A `pitch:` leaf bakes a TILE that repeats with no seam: the sample one
    /// tile over equals the sample here, for every pattern with a period, and
    /// the tile's metric length is `cells · pitch`.
    #[test]
    fn a_pitch_tile_repeats_with_no_seam() {
        for (pat, cells) in [
            ("checker", 2.0),
            ("grid", 1.0),
            ("dots", 8.0),
            ("voronoi", 8.0),
            ("noise", 8.0),
            ("wave", 1.0),
        ] {
            let s = spec_from_def(&json!({"pattern": pat, "pitch": 0.05}), false).unwrap();
            assert!((s.tile_m.unwrap() - cells * 0.05).abs() < 1e-12, "{pat}");
            for (x, y) in [(0.013, 0.47), (0.5, 0.021), (0.77, 0.93)] {
                for (dx, dy) in [(1.0, 0.0), (0.0, 1.0), (-1.0, 2.0)] {
                    let (a, b) = (sample(&s, x, y), sample(&s, x + dx, y + dy));
                    for k in 0..3 {
                        assert!(
                            (a[k] - b[k]).abs() < 1e-9,
                            "{pat} at ({x}, {y}) + ({dx}, {dy})"
                        );
                    }
                }
            }
        }
        // gradient has no period: it keeps the region bake
        let g = spec_from_def(&json!({"pattern": "gradient", "pitch": 0.05}), false).unwrap();
        assert!(g.tile_m.is_none());
        // the region spec of a pitch leaf is the old 1/p repeats, no tile
        let r = region_spec_from_def(&json!({"pattern": "noise", "pitch": 0.05}), false).unwrap();
        assert!(r.tile_m.is_none() && (r.scale - 20.0).abs() < 1e-9 && r.period == 0);
    }

    /// The mean distance between the rising crossings of the middle value along one row, in cells
    /// of the row. A crossing is linear between two samples.
    fn period_of(row: &[f64]) -> f64 {
        let mid = 0.5
            * (row.iter().copied().fold(f64::MAX, f64::min)
                + row.iter().copied().fold(f64::MIN, f64::max));
        let up: Vec<f64> = (1..row.len())
            .filter(|&i| row[i - 1] < mid && row[i] >= mid)
            .map(|i| i as f64 - 1.0 + (mid - row[i - 1]) / (row[i] - row[i - 1]))
            .collect();
        (up[up.len() - 1] - up[0]) / (up.len() - 1) as f64
    }

    /// REGRESSION (AF-293). A `wave` of `pitch: p` repeated at 0.987 p. The period is measured
    /// on the baked picture of a face of 1 m, on the solid field, and on the strip and the tile
    /// that the export repeats. `scale:` keeps the count of the Wave node of Blender.
    #[test]
    fn a_wave_repeats_at_its_pitch() {
        let leaf = |more: Value| {
            let mut t = json!({"pattern": "wave", "colours": [[0, 0, 0], [1, 1, 1]]});
            t.as_object_mut()
                .unwrap()
                .extend(more.as_object().unwrap().clone());
            t
        };
        for pitch in [0.05, 0.08, 0.031] {
            let t = leaf(json!({"pitch": pitch}));
            let region = TexNode::Leaf(region_spec_from_def(&t, false).unwrap());
            let px = 2048;
            let picture = bake_node(&region, px, false);
            let row: Vec<f64> = picture.rgb[..px as usize * 3]
                .iter()
                .step_by(3)
                .map(|&c| c.into())
                .collect();
            let baked = period_of(&row) / px as f64;
            assert!(
                (baked / pitch - 1.0).abs() < 1e-3,
                "baked: {baked} for {pitch}"
            );
            let spec = spec_from_def(&t, false).unwrap();
            assert!(
                (spec.tile_m.unwrap() - pitch).abs() < 1e-12,
                "the tile is one band"
            );
            let solid = region_spec_from_def(&t, false).unwrap();
            let row: Vec<f64> = (0..4000)
                .map(|i| sample3(&solid, [0.0, 0.0, i as f64 / 4000.0 * solid.scale])[0])
                .collect();
            let field = period_of(&row) / 4000.0;
            assert!(
                (field / pitch - 1.0).abs() < 1e-3,
                "solid: {field} for {pitch}"
            );
            assert!((strip_period_m(solid.scale) / pitch - 1.0).abs() < 1e-12);
        }
        let by_scale = spec_from_def(&leaf(json!({"scale": 20.0})), false).unwrap();
        assert_eq!(by_scale.scale, 20.0);
    }

    #[test]
    fn a_broken_image_bakes_the_loud_magenta_marker() {
        let s = spec_from_def(&json!({"image": "nope.png", "scale": 1.0}), false).unwrap();
        assert_eq!(s.kind, Kind::MissingTexture);
        assert_eq!(s.base, [1.0, 0.0, 1.0]);
    }

    #[test]
    fn an_image_that_loads_is_not_this_module_s_business() {
        assert!(spec_from_def(&json!({"image": "ok.png", "scale": 1.0}), true).is_none());
    }

    #[test]
    fn noise_is_deterministic_and_covers_its_range() {
        let s = spec("noise", 8.0);
        let mut lo = 1.0f64;
        let mut hi = 0.0f64;
        for i in 0..64 {
            for j in 0..64 {
                let v = sample(&s, i as f64 / 64.0, j as f64 / 64.0)[0];
                lo = lo.min(v);
                hi = hi.max(v);
            }
        }
        assert!(hi - lo > 0.3, "the field varies");
        assert_eq!(sample(&s, 0.3, 0.7), sample(&s, 0.3, 0.7), "deterministic");
    }

    #[test]
    fn a_bake_round_trips_through_the_png_encoder() {
        let img = bake_node(&spec("checker", 4.0).into(), 32, true);
        assert_eq!(img.rgb.len(), 32 * 32 * 3);
        let png = img.png();
        assert_eq!(&png[..4], &[0x89, b'P', b'N', b'G']);
        assert!(png.len() < 1000, "a checker compresses hard: {}", png.len());
    }

    #[test]
    fn the_box_unwrap_gives_a_cube_face_its_own_square() {
        // The +z cap of the unit cube: two triangles, both projecting on z, so
        // every corner lands on a corner of the unit square.
        let pos = vec![
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [1.0, 1.0, 0.0],
            [0.0, 1.0, 0.0],
            [0.0, 0.0, 1.0],
            [1.0, 0.0, 1.0],
            [1.0, 1.0, 1.0],
            [0.0, 1.0, 1.0],
        ];
        let tris = vec![[4u32, 5, 6], [4, 6, 7], [0, 1, 5]];
        let uv = box_uv(&pos, &tris);
        assert_eq!(uv.len(), 9);
        // the cap triangles drop z
        assert_eq!(uv[0], [0.0, 0.0]);
        assert_eq!(uv[2], [1.0, 1.0]);
        // the -y wall drops y, so its corners use (x, z) and are NOT the same
        // pair the cap gave vertex 5.
        assert_eq!(uv[7], [1.0, 0.0]);
        assert_eq!(uv[8], [1.0, 1.0]);
    }

    /// A picture is not mirrored from outside on any side of a box (AF-397): `u × v = n̂`, and `v`
    /// is up on each wall.
    #[test]
    fn the_box_unwrap_mirrors_no_side() {
        let corner = |k: usize| [k & 1, k >> 1 & 1, k >> 2].map(|b| b as f64 * 0.4 - 0.1);
        let pos: Vec<[f64; 3]> = (0..8).map(corner).collect();
        let sides: [([u32; 3], [f64; 3]); 6] = [
            ([1, 3, 5], [0.0, 0.0, 1.0]),
            ([0, 4, 2], [0.0, 0.0, 1.0]),
            ([2, 6, 3], [0.0, 0.0, 1.0]),
            ([0, 1, 4], [0.0, 0.0, 1.0]),
            ([4, 5, 6], [0.0, 1.0, 0.0]),
            ([0, 2, 1], [0.0, -1.0, 0.0]),
        ];
        for (t, up) in sides {
            for uv in [box_uv(&pos, &[t]), metric_box_uv(&pos, &[t])] {
                let d = |a: usize, k: usize| uv[a][k] - uv[0][k];
                // a triangle that winds counter-clockwise from outside does so in the picture
                assert!(d(1, 0) * d(2, 1) - d(2, 0) * d(1, 1) > 0.0, "{t:?} {uv:?}");
                for c in 1..3 {
                    let (p, q) = (pos[t[c] as usize], pos[t[0] as usize]);
                    let rise: f64 = (0..3).map(|k| (p[k] - q[k]) * up[k]).sum();
                    assert!((rise > 0.0) == (d(c, 1) > 1e-9), "{t:?} {uv:?}");
                }
            }
        }
    }

    #[test]
    fn the_flow_band_peaks_where_the_author_put_it() {
        let img = bake_flow(0.25, 0.2, 64);
        let at = |u: f64| img.rgb[3 * ((u * 64.0) as usize)] as u32;
        assert!(
            at(0.25) > at(0.75),
            "the pulse sits at flow, not opposite it"
        );
        assert!(at(0.75) > 0, "the ambient wire never goes fully dark");
    }

    fn px_at(img: &Image, fx: f64, fy: f64) -> [u8; 3] {
        let i = ((fx * img.w as f64) as u32).min(img.w - 1);
        let j = ((fy * img.h as f64) as u32).min(img.h - 1);
        let at = ((j * img.w + i) * 3) as usize;
        [img.rgb[at], img.rgb[at + 1], img.rgb[at + 2]]
    }

    /// `fx` such that `bake_decal_stack`'s pixel there reads model coordinate
    /// `u` along the shared frame's own `tu` — the inverse of the mapping
    /// `bake_decal_stack` itself applies, so a test can name a MODEL-SPACE
    /// point (a radius, an offset) instead of a magic pixel fraction.
    fn fx_of_u(frame: &DecalFrame, u: f64) -> f64 {
        (u - frame.min_u) / (frame.max_u - frame.min_u)
    }
    fn fy_of_v(frame: &DecalFrame, v: f64) -> f64 {
        (frame.max_v - v) / (frame.max_v - frame.min_v)
    }

    /// The alpha of a decal picture cuts the mask, and a transparent texel gives no fringe
    /// of its own colour. Outside the footprint the host shows.
    #[test]
    fn the_alpha_of_a_decal_picture_cuts_it() {
        let rgba = [0, 255, 0, 0, 255, 0, 0, 255].to_vec();
        let im = DecalImage {
            w: 2,
            h: 1,
            rgba,
            decode: Decode::Srgb,
            nearest: false,
        };
        assert_eq!(im.at(-0.9, 0.0), ([0.0; 3], 0.0));
        assert_eq!(im.at(0.9, 0.0), ([1.0, 0.0, 0.0], 1.0));
        assert_eq!(im.at(0.0, 0.0), ([1.0, 0.0, 0.0], 0.5));
        assert_eq!(im.at(1.1, 0.0).1, 0.0);
    }

    /// `gallery/decal_placard`'s ring: a big HAZARD disc, then a smaller STEEL
    /// disc painted back over its centre, both marks at the SAME anchor (the
    /// author places `ring_o` and `ring_i` at the same `@ (22%, 42%)`, so both
    /// decals' tangent frames coincide — `o`/`tu`/`tv` are identical below,
    /// same as `finish::Decal::frame` reads off two marks at one anchor).
    /// TECH_DEBT.md, "A STACKED flush decal keeps only the top layer's
    /// raster": before this fix, the STEEL layer's own raster used the flat
    /// HOST colour (the board's own steel) wherever its own smaller mask did
    /// not reach — so the composite showed steel-over-host, not
    /// steel-over-hazard. `bake_decal_stack` must show the HAZARD layer
    /// wherever the inner (steel) layer's mask has fallen to 0 but the outer
    /// (hazard) layer's has not.
    /// `grid(…) on S of { quad(…) }` and `radial(…)`: each mark has its own mask, size and turn.
    #[test]
    fn each_mark_of_a_field_has_its_own_mask() {
        let (c, s) = (0.6, 0.8);
        let mark = |x: f64, hw: f64, turned: bool| DecalLayer {
            is_disc: false,
            hw,
            hh: 0.01,
            o: [x, 0.0, 0.0],
            tu: if turned { [c, s, 0.0] } else { [1.0, 0.0, 0.0] },
            tv: if turned {
                [-s, c, 0.0]
            } else {
                [0.0, 1.0, 0.0]
            },
            color: [1.0, 0.0, 0.0],
            pattern: None,
            image: None,
        };
        let layers = [
            mark(0.0, 0.02, false),
            mark(0.1, 0.02, false),
            mark(0.2, 0.04, true),
        ];
        let frame = decal_stack_frame(&layers, 1.25);
        let sheet = DecalSheet::new(&layers, 1.25, 512);
        let red = |x: f64, y: f64| {
            let raw = |t: [f64; 3]| (x - layers[2].o[0]) * t[0] + y * t[1];
            let [u, v] =
                normalize_decal_uv([raw(layers[2].tu), raw(layers[2].tv)], &layers[2], &frame);
            sheet.over([u, 1.0 - v], [0.0; 3])[0].round()
        };
        assert_eq!(
            [red(0.0, 0.0), red(0.1, 0.0), red(0.2, 0.0)],
            [1.0; 3],
            "the centre of each mark"
        );
        assert_eq!(
            [red(0.05, 0.0), red(0.15, 0.0)],
            [0.0; 2],
            "between two marks"
        );
        assert_eq!(
            [red(0.2 + 0.035 * c, 0.035 * s), red(0.235, 0.0)],
            [1.0, 0.0],
            "the turn of a mark"
        );
    }

    #[test]
    fn a_stacked_decal_shows_the_layer_below_it_not_the_host() {
        let o = [0.0, 0.0, 0.0];
        let tu = [1.0, 0.0, 0.0];
        let tv = [0.0, 1.0, 0.0];
        let hazard = [0.95, 0.72, 0.06];
        let steel = [0.3, 0.33, 0.38];
        let host = steel; // decal_placard's board is ALSO steel — the case
                          // that made the pre-fix bug invisible at the centre
                          // and visible only in the annulus.
        let outer = DecalLayer {
            is_disc: true,
            hw: 0.2,
            hh: 0.2,
            o,
            tu,
            tv,
            color: hazard,
            pattern: None,
            image: None,
        };
        let inner = DecalLayer {
            is_disc: true,
            hw: 0.11,
            hh: 0.11,
            o,
            tu,
            tv,
            color: steel,
            pattern: None,
            image: None,
        };
        let margin = 1.25;
        let layers = [outer, inner];
        let frame = decal_stack_frame(&layers, margin);
        let stacked = bake_decal_stack(&layers, host, margin, 128);

        // Centre: inside BOTH discs — the TOP (inner, steel) layer wins.
        let (fx0, fy0) = (fx_of_u(&frame, 0.0), fy_of_v(&frame, 0.0));
        assert_eq!(
            px_at(&stacked, fx0, fy0),
            [srgb(steel[0]), srgb(steel[1]), srgb(steel[2])],
            "centre shows the top layer"
        );
        // The ANNULUS, a radius between the two discs (0.15, strictly between
        // inner's 0.11 and outer's 0.2) — this is the region the bug painted
        // wrong. It must show HAZARD, the layer below, not `host`.
        let (fxa, fya) = (fx_of_u(&frame, 0.15), fy_of_v(&frame, 0.0));
        assert_eq!(
            px_at(&stacked, fxa, fya),
            [srgb(hazard[0]), srgb(hazard[1]), srgb(hazard[2])],
            "the annulus shows the layer below the top one, not the host"
        );

        // The single-layer bake (no stacking — what the pre-fix code always
        // did) is the regression this proves: with ONLY the top layer, the
        // annulus point falls back to `host`, which is what the bug report
        // describes ("shows over the steel host, not the hazard disc").
        let solo_frame = decal_stack_frame(&[inner], margin);
        let unstacked = bake_decal_stack(&[inner], host, margin, 128);
        let (fxu, fyu) = (fx_of_u(&solo_frame, 0.15), fy_of_v(&solo_frame, 0.0));
        assert_eq!(
            px_at(&unstacked, fxu, fyu),
            [srgb(host[0]), srgb(host[1]), srgb(host[2])],
            "unstacked, the same point falls back to the host, proving the layers differ"
        );
    }

    /// `gallery/decal_placard` really stacks FIVE marks at FOUR distinct
    /// anchors (`band`, `hot`, `ring`, `plate`) on ONE shared face — a decal
    /// target resolves at FACE granularity (decals are zero-geometry, so
    /// there is no finer mesh selection to make), so every layer ends up on
    /// the SAME surviving composite slot. Framing the image to only the LAST
    /// layer's own small margin — what a naive per-layer loop would do — would
    /// crop every OTHER anchor's disc out of `[0, 1]` before the bake ever
    /// sees it. `decal_stack_frame` must span the UNION of every layer's own
    /// footprint, so a layer far from the last one still bakes at its own,
    /// undistorted, correct location.
    #[test]
    fn a_multi_anchor_stack_frames_every_layer_not_just_the_last() {
        let tu = [1.0, 0.0, 0.0];
        let tv = [0.0, 1.0, 0.0];
        let red = [0.86, 0.14, 0.1];
        let dark = [0.14, 0.15, 0.18];
        let host = [0.3, 0.33, 0.38];
        // Two marks half a metre apart — far outside either one's own margin.
        let near = DecalLayer {
            is_disc: true,
            hw: 0.1,
            hh: 0.1,
            o: [0.0, 0.0, 0.0],
            tu,
            tv,
            color: red,
            pattern: None,
            image: None,
        };
        let far = DecalLayer {
            is_disc: true,
            hw: 0.05,
            hh: 0.05,
            o: [0.5, 0.0, 0.0],
            tu,
            tv,
            color: dark,
            pattern: None,
            image: None,
        };
        let margin = 1.25;
        let layers = [near, far];
        let frame = decal_stack_frame(&layers, margin);
        let img = bake_decal_stack(&layers, host, margin, 256);

        let at_model = |u: f64, v: f64| px_at(&img, fx_of_u(&frame, u), fy_of_v(&frame, v));
        assert_eq!(
            at_model(0.0, 0.0),
            [srgb(red[0]), srgb(red[1]), srgb(red[2])],
            "the FIRST layer's own disc still bakes at its own spot"
        );
        assert_eq!(
            at_model(0.5, 0.0),
            [srgb(dark[0]), srgb(dark[1]), srgb(dark[2])],
            "the LAST layer's own disc bakes at ITS spot too"
        );
        assert_eq!(
            at_model(0.25, 0.0),
            [srgb(host[0]), srgb(host[1]), srgb(host[2])],
            "the gap between them is the host, not either disc"
        );
    }
}

#[cfg(test)]
mod tree_tests {
    //! The texture tree (plan §2.3, §2.5, §2.6): `mix`, the coherence law, and
    //! the image leaf.
    use super::*;
    use serde_json::json;

    fn b64(data: &[u8]) -> String {
        const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut out = String::new();
        for c in data.chunks(3) {
            let b = [c[0], *c.get(1).unwrap_or(&0), *c.get(2).unwrap_or(&0)];
            let n = ((b[0] as u32) << 16) | ((b[1] as u32) << 8) | b[2] as u32;
            out.push(A[(n >> 18) as usize & 63] as char);
            out.push(A[(n >> 12) as usize & 63] as char);
            out.push(if c.len() > 1 {
                A[(n >> 6) as usize & 63] as char
            } else {
                '='
            });
            out.push(if c.len() > 2 {
                A[n as usize & 63] as char
            } else {
                '='
            });
        }
        out
    }

    /// A 2 x 2 PNG as a `data:` URI. Texels, row 0 first:
    /// (0,0) black, (1,0) white, (0,1) grey 128, (1,1) (64, 0, 255).
    fn tiny_png_uri() -> String {
        let rgb = [0, 0, 0, 255, 255, 255, 128, 128, 128, 64, 0, 255];
        format!(
            "data:image/png;base64,{}",
            b64(&png::encode_rgb8(2, 2, &rgb))
        )
    }

    /// REGRESSION (AF-382). The top of `cube(0.3)` lies in a cell border of a `pitch: 0.1`
    /// pattern: a grid painted it with its line colour, and a checker took a side at random.
    #[test]
    fn a_flat_face_in_a_cell_border_reads_the_cell_inside_it() {
        let leaf =
            |p: &str| build(&json!({"$": "TextureDef", "pattern": p, "pitch": 0.1, "colours": []}));
        let at = |n: &TexNode, x: f64, z: f64, up: f64| {
            let solid = SolidAt {
                p: [x, 0.0, z],
                lo: [-0.15; 3],
                span: [0.3; 3],
                n: [0.0, 0.0, up],
            };
            sample_node_at(
                n,
                &Sample {
                    uv: [0.0; 2],
                    puv: [0.0; 2],
                    solid: Some(solid),
                },
            )
        };
        let (grid, checker, dots) = (leaf("grid"), leaf("checker"), leaf("dots"));
        for side in [1.0, -1.0] {
            for noise in [-1e-9, 0.0, 1e-9] {
                let z = side * 0.15 + noise;
                // the line at x = 0.05 and the pane beside it
                assert_ne!(at(&grid, 0.05, z, side), at(&grid, 0.0, z, side));
                assert_eq!(
                    at(&checker, 0.0, z, side),
                    at(&checker, 0.0, side * 0.1, 0.0)
                );
                assert_eq!(at(&dots, 0.01, z, side), at(&dots, 0.01, side * 0.1, 0.0));
            }
        }
        // a mirrored copy turns the winding in texture space, and the normal stays outward
        let t = [[0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
        assert_eq!(face_normal(&t, false), [0.0, 0.0, 1.0]);
        assert_eq!(face_normal(&t, true), [0.0, 0.0, -1.0]);
        assert_eq!(face_normal(&[[0.0; 3]; 3], false), [0.0; 3]);
    }

    /// AF-362: a tree gives the same value with and without the parts that a constant removes,
    /// and no pattern stays where no sample can show it.
    #[test]
    fn a_constant_factor_folds_away() {
        let noise = json!({"$": "TextureDef", "pattern": "noise", "scale": 5, "colours": []});
        let op = |op: &str, args: Value| json!({"$": "TexOp", "op": op, "args": args});
        let off = op(
            "mul",
            json!([0, op("smoothstep", json!([noise, 0.4, 0.6]))]),
        );
        let raw = |v: &Value| {
            let mut b = TreeBuilder {
                base_dir: None,
                jpeg: None,
                cache: HashMap::new(),
                notes: Vec::new(),
                digests: Vec::new(),
            };
            b.node(v, 0).unwrap()
        };
        for (v, constant) in [
            (off.clone(), true),
            (
                op("mix", json!([[0.7, 0.6, 0.5], [0.2, 0.2, 0.2], off])),
                true,
            ),
            (op("add", json!([0.5, op("mul", json!([0.2, off]))])), true),
            (op("mix", json!([noise, [0.2, 0.2, 0.2], off])), false),
            (op("mul", json!([1, noise])), false),
            (op("sub", json!([noise, 0])), false),
            (op("mix", json!([noise, [0.2, 0.2, 0.2], 1])), false),
        ] {
            let node = build(&v);
            assert_eq!(matches!(node, TexNode::Const(_)), constant, "{v}");
            for i in 0..40 {
                let (x, y) = (i as f64 * 0.137, i as f64 * 0.071);
                assert_eq!(sample_node(&node, x, y), sample_node(&raw(&v), x, y), "{v}");
            }
        }
    }

    #[test]
    fn a_solid_tree_reads_the_solid_view_and_an_image_the_uv() {
        let leaf = build(&json!({"$": "TextureDef", "pattern": "wave", "scale": 3, "colours": []}));
        let at = |x: f64| Sample {
            uv: [0.0, 0.0],
            puv: [0.9, 0.9],
            solid: Some(SolidAt {
                p: [x, 0.5, 0.5],
                lo: [0.0; 3],
                span: [1.0; 3],
                n: [0.0; 3],
            }),
        };
        assert_eq!(
            sample_node_at(&leaf, &at(0.1)),
            sample3(
                &region_spec_from_def(
                    &json!({"pattern": "wave", "scale": 3, "colours": []}),
                    false
                )
                .unwrap(),
                solid_coord(
                    &region_spec_from_def(
                        &json!({"pattern": "wave", "scale": 3, "colours": []}),
                        false
                    )
                    .unwrap(),
                    [0.1, 0.5, 0.5],
                    [0.0; 3],
                    [1.0; 3]
                )
            )
        );
        assert!(leaf.reads(true).space && leaf.reads(false).chart);
        let img = build(&image_leaf("srgb", "nearest"));
        assert!(!img.reads(true).space && img.reads(true).chart);
    }

    fn image_leaf(decode: &str, filter: &str) -> Value {
        json!({"$": "TextureDef", "image": tiny_png_uri(), "decode": decode, "filter": filter})
    }

    fn build(v: &Value) -> TexNode {
        node_from_value(v, None).unwrap()
    }

    fn close(a: [f64; 3], b: [f64; 3], tol: f64, what: &str) {
        for k in 0..3 {
            assert!((a[k] - b[k]).abs() <= tol, "{what}: {a:?} vs {b:?}");
        }
    }

    fn mix_of(a: Value, b: Value, m: Value) -> Value {
        json!({"$": "TexOp", "op": "mix", "args": [a, b, m]})
    }

    /// Points that avoid the exact cell edges of the patterns.
    fn points() -> Vec<(f64, f64)> {
        let mut v = Vec::new();
        for i in 0..23 {
            for j in 0..19 {
                v.push((0.0137 + i as f64 * 0.0431, 0.0291 + j as f64 * 0.0527));
            }
        }
        v
    }

    fn noise() -> Value {
        json!({"$": "TextureDef", "pattern": "noise", "scale": 5.0, "colours": []})
    }

    #[test]
    fn a_number_is_grey_and_an_array_is_a_colour() {
        assert_eq!(sample_node(&build(&json!(0.25)), 0.3, 0.7), [0.25; 3]);
        assert_eq!(
            sample_node(&build(&json!([0.1, 0.2, 0.3])), 0.3, 0.7),
            [0.1, 0.2, 0.3]
        );
    }

    #[test]
    fn mix_hits_its_endpoints_and_is_the_identity_on_equal_arguments() {
        let (a, b) = (json!([0.9, 0.2, 0.1]), json!([0.1, 0.3, 0.8]));
        let m0 = build(&mix_of(a.clone(), b.clone(), json!(0)));
        let m1 = build(&mix_of(a.clone(), b.clone(), json!(1)));
        let ma = build(&mix_of(a.clone(), a.clone(), noise()));
        for (x, y) in points() {
            assert_eq!(sample_node(&m0, x, y), [0.9, 0.2, 0.1]);
            close(sample_node(&m1, x, y), [0.1, 0.3, 0.8], 1e-15, "mix(a,b,1)");
            close(sample_node(&ma, x, y), [0.9, 0.2, 0.1], 1e-15, "mix(a,a,m)");
        }
    }

    #[test]
    fn a_grey_mask_gives_the_affine_point_and_mix_does_not_clamp() {
        let (a, b) = (json!([0.0, 0.4, 1.0]), json!([1.0, 0.0, 0.5]));
        let q = build(&mix_of(a.clone(), b.clone(), json!(0.25)));
        close(
            sample_node(&q, 0.2, 0.2),
            [0.25, 0.3, 0.875],
            1e-15,
            "m = 0.25",
        );
        let over = build(&mix_of(a, b, json!(2.0)));
        close(
            sample_node(&over, 0.2, 0.2),
            [2.0, -0.4, 0.0],
            1e-15,
            "m = 2",
        );
    }

    #[test]
    fn the_mask_reduces_by_luminance() {
        // A coloured mask (1, 0, 0) reads 0.2126.
        let t = build(&mix_of(json!(0), json!(1), json!([1.0, 0.0, 0.0])));
        close(sample_node(&t, 0.5, 0.5), [0.2126; 3], 1e-15, "L of red");
    }

    #[test]
    fn a_leaf_with_colours_is_a_mix_of_the_colours_by_the_raw_field() {
        // The coherence law of plan §2.7 and §13.
        let (a, b) = (json!([0.9, 0.2, 0.1]), json!([0.05, 0.4, 0.7]));
        for pat in [
            "wave", "noise", "voronoi", "checker", "grid", "dots", "gradient",
        ] {
            let leaf = json!({"$": "TextureDef", "pattern": pat, "scale": 8.0,
                              "colours": [a.clone(), b.clone()]});
            let raw = json!({"$": "TextureDef", "pattern": pat, "scale": 8.0,
                             "range": [0.0, 1.0], "colours": []});
            let tree = mix_of(a.clone(), b.clone(), raw);
            let (l, t) = (build(&leaf), build(&tree));
            for (x, y) in points() {
                close(sample_node(&l, x, y), sample_node(&t, x, y), 1e-12, pat);
            }
        }
    }

    #[test]
    fn luminance_commutes_with_mix() {
        let a = json!({"$": "TextureDef", "pattern": "voronoi", "scale": 3.0,
                       "colours": [[0.9, 0.1, 0.2], [0.2, 0.8, 0.3]]});
        let b = json!([0.3, 0.6, 0.9]);
        let tree = build(&mix_of(a.clone(), b.clone(), noise()));
        let (na, nb, nm) = (build(&a), build(&b), build(&noise()));
        for (x, y) in points() {
            let lhs = luminance(sample_node(&tree, x, y));
            let m = luminance(sample_node(&nm, x, y));
            let (la, lb) = (
                luminance(sample_node(&na, x, y)),
                luminance(sample_node(&nb, x, y)),
            );
            assert!((lhs - (la + m * (lb - la))).abs() <= 1e-12, "at ({x}, {y})");
        }
    }

    fn op_of(op: &str, args: Vec<Value>) -> Value {
        json!({"$": "TexOp", "op": op, "args": args})
    }

    /// Step 2 (plan §2.0): each operation is its formula, point by point.
    #[test]
    fn the_ring_operations_and_point_functions_are_their_formulas() {
        let c = json!({"$": "TextureDef", "pattern": "checker", "scale": 4.0,
                       "colours": [[0.9, 0.1, 0.2], [0.2, 0.8, 0.3]]});
        let n = noise();
        let (nc, nn) = (build(&c), build(&n));
        let mul = build(&op_of("mul", vec![json!(0.5), c.clone()]));
        let add = build(&op_of("add", vec![json!([0.1, 0.2, 0.3]), c.clone()]));
        let sub = build(&op_of("sub", vec![json!(1), n.clone()]));
        let ss = build(&op_of(
            "smoothstep",
            vec![n.clone(), json!(0.45), json!(0.55)],
        ));
        let cl = build(&op_of("clamp", vec![n.clone(), json!(0.4), json!(0.6)]));
        let rm = build(&op_of("remap", vec![c.clone(), json!(0.2), json!(0.8)]));
        for (x, y) in points() {
            let (vc, vn) = (sample_node(&nc, x, y), sample_node(&nn, x, y));
            let l = luminance(vn);
            assert_eq!(sample_node(&mul, x, y), vc.map(|k| 0.5 * k));
            let want = [0.1 + vc[0], 0.2 + vc[1], 0.3 + vc[2]];
            assert_eq!(sample_node(&add, x, y), want);
            assert_eq!(sample_node(&sub, x, y), vn.map(|k| 1.0 - k));
            let u = ((l - 0.45) / (0.55 - 0.45)).clamp(0.0, 1.0);
            assert_eq!(sample_node(&ss, x, y), [u * u * (3.0 - 2.0 * u); 3]);
            assert_eq!(sample_node(&cl, x, y), [l.clamp(0.4, 0.6); 3]);
            assert_eq!(sample_node(&rm, x, y), vc.map(|k| 0.2 + (0.8 - 0.2) * k));
        }
    }

    /// `smoothstep` is the hard mask r49 lacked: a narrow edge puts most of a
    /// noise field at 0 or 1, where the raw field sits near its middle.
    #[test]
    fn a_narrow_smoothstep_makes_a_hard_mask() {
        let n = noise();
        let ss = build(&op_of(
            "smoothstep",
            vec![n.clone(), json!(0.48), json!(0.52)],
        ));
        let raw = build(&n);
        let (mut hard, mut mid) = (0, 0);
        let pts = points();
        for &(x, y) in &pts {
            let v = sample_node(&ss, x, y)[0];
            if !(0.01..=0.99).contains(&v) {
                hard += 1;
            }
            if (0.3..=0.7).contains(&sample_node(&raw, x, y)[0]) {
                mid += 1;
            }
        }
        assert!(
            hard * 10 >= pts.len() * 7,
            "{hard} of {} at 0 or 1",
            pts.len()
        );
        assert!(mid * 2 >= pts.len(), "the raw noise sits mid-range: {mid}");
    }

    /// `remap` of the raw field equals the leaf with that `range:` (plan §13).
    #[test]
    fn remap_of_the_raw_field_is_the_range_leaf() {
        for pat in ["wave", "noise", "checker", "voronoi"] {
            let raw = json!({"$": "TextureDef", "pattern": pat, "scale": 6.0,
                             "colours": [], "range": [0.0, 1.0]});
            let ranged = json!({"$": "TextureDef", "pattern": pat, "scale": 6.0,
                                "colours": [], "range": [0.22, 0.4]});
            let rm = build(&op_of("remap", vec![raw, json!(0.22), json!(0.4)]));
            let leaf = build(&ranged);
            for (x, y) in points() {
                assert_eq!(sample_node(&rm, x, y), sample_node(&leaf, x, y), "{pat}");
            }
        }
    }

    #[test]
    fn each_leaf_keeps_its_own_frequency() {
        let slow = json!({"$": "TextureDef", "pattern": "checker", "scale": 2.0,
                          "colours": [[1, 1, 1], [0, 0, 0]]});
        let fast = json!({"$": "TextureDef", "pattern": "checker", "scale": 8.0,
                          "colours": [[1, 1, 1], [0, 0, 0]]});
        let tree = build(&mix_of(slow.clone(), fast.clone(), json!(0.5)));
        let (s, f) = (build(&slow), build(&fast));
        for (x, y) in points() {
            let want = 0.5 * (sample_node(&s, x, y)[0] + sample_node(&f, x, y)[0]);
            assert!((sample_node(&tree, x, y)[0] - want).abs() <= 1e-15);
        }
    }

    #[test]
    fn an_image_reads_nearest_at_a_centre_and_between_by_filter() {
        let nearest = build(&image_leaf("linear", "nearest"));
        let linear = build(&image_leaf("linear", "linear"));
        // A texel centre: the two filters agree.
        for (x, y, want) in [
            (0.25, 0.25, 0.0),
            (0.75, 0.25, 1.0),
            (0.25, 0.75, 128.0 / 255.0),
        ] {
            close(
                sample_node(&nearest, x, y),
                [want; 3],
                1e-15,
                "nearest centre",
            );
            close(
                sample_node(&linear, x, y),
                [want; 3],
                1e-15,
                "linear centre",
            );
        }
        // Halfway between texel (0,0) and texel (1,0): linear gives the mean,
        // nearest gives the texel that holds the point (column 1).
        close(
            sample_node(&linear, 0.5, 0.25),
            [0.5; 3],
            1e-15,
            "linear between",
        );
        close(
            sample_node(&nearest, 0.5, 0.25),
            [1.0; 3],
            1e-15,
            "nearest between",
        );
        // Row 0 is the first row stored: the TOP of the image.
        close(sample_node(&nearest, 0.25, 0.1), [0.0; 3], 1e-15, "top row");
        close(
            sample_node(&nearest, 0.25, 0.9),
            [128.0 / 255.0; 3],
            1e-15,
            "bottom row",
        );
    }

    #[test]
    fn bilinear_blends_four_texels() {
        let linear = build(&image_leaf("linear", "linear"));
        // The middle of the 2 x 2 image: the mean of the four texels, per channel.
        let c = sample_node(&linear, 0.5, 0.5);
        close(
            c,
            [
                (0.0 + 1.0 + 128.0 / 255.0 + 64.0 / 255.0) / 4.0,
                (0.0 + 1.0 + 128.0 / 255.0 + 0.0) / 4.0,
                (0.0 + 1.0 + 128.0 / 255.0 + 1.0) / 4.0,
            ],
            1e-15,
            "centre of four texels",
        );
    }

    #[test]
    fn the_decode_is_part_of_the_leaf() {
        let srgb = build(&image_leaf("srgb", "nearest"));
        let lin = build(&image_leaf("linear", "nearest"));
        // Byte 128.
        close(
            sample_node(&srgb, 0.25, 0.75),
            [0.2158605; 3],
            1e-6,
            "srgb 128",
        );
        close(
            sample_node(&lin, 0.25, 0.75),
            [0.5019608; 3],
            1e-6,
            "linear 128",
        );
        // An absent decode reads as sRGB, and an absent filter as linear.
        let bare = build(&json!({"$": "TextureDef", "image": tiny_png_uri()}));
        close(
            sample_node(&bare, 0.25, 0.75),
            [0.2158605; 3],
            1e-6,
            "default decode",
        );
        close(
            sample_node(&bare, 0.5, 0.25),
            sample_node(&build(&image_leaf("srgb", "linear")), 0.5, 0.25),
            0.0,
            "default filter",
        );
        let null = build(&json!({"$": "TextureDef", "image": tiny_png_uri(),
                                 "decode": null, "filter": null}));
        close(
            sample_node(&null, 0.25, 0.75),
            [0.2158605; 3],
            1e-6,
            "null decode",
        );
    }

    #[test]
    fn an_image_repeats() {
        for filter in ["nearest", "linear"] {
            let t = build(&image_leaf("linear", filter));
            for (x, y) in [(0.25, 0.25), (0.6, 0.35), (0.9, 0.8)] {
                let base = sample_node(&t, x, y);
                close(sample_node(&t, x + 1.0, y), base, 1e-12, "x + 1");
                close(sample_node(&t, x, y + 3.0), base, 1e-12, "y + 3");
                close(sample_node(&t, x - 2.0, y - 1.0), base, 1e-12, "negative");
            }
            close(
                sample_node(&t, 1.25, 0.25),
                sample_node(&t, 0.25, 0.25),
                1e-12,
                "x = 1.25",
            );
        }
    }

    #[test]
    fn an_image_in_a_mix_is_a_leaf_like_any_other() {
        let img = image_leaf("linear", "nearest");
        let t = build(&mix_of(json!([1.0, 0.0, 0.0]), json!([0.0, 0.0, 1.0]), img));
        // The mask at texel (1,0) is white: the result is the second argument.
        close(
            sample_node(&t, 0.75, 0.25),
            [0.0, 0.0, 1.0],
            1e-15,
            "white mask",
        );
        close(
            sample_node(&t, 0.25, 0.25),
            [1.0, 0.0, 0.0],
            1e-15,
            "black mask",
        );
    }

    #[test]
    fn one_image_decodes_once_per_tree() {
        let img = image_leaf("linear", "nearest");
        let t = build(&mix_of(img.clone(), img.clone(), img));
        let TexNode::Mix(a, b, m) = t else {
            panic!("a mix")
        };
        let (TexNode::Image(a, _), TexNode::Image(b, _), TexNode::Image(m, _)) = (*a, *b, *m)
        else {
            panic!("three images")
        };
        assert!(Arc::ptr_eq(&a, &b) && Arc::ptr_eq(&b, &m));
    }

    #[test]
    fn an_image_that_does_not_load_is_the_marker_with_a_note() {
        let leaf = json!({"$": "TextureDef", "image": "no/such/file.png"});
        let (n, notes) = node_from_value_noted(&leaf, None).unwrap();
        assert!(matches!(&n, TexNode::Leaf(s) if s.kind == Kind::MissingTexture));
        assert_eq!(notes.len(), 1);
        assert!(notes[0].contains("no/such/file.png"), "{notes:?}");
        // A corrupt PNG says why.
        let bad = format!(
            "data:image/png;base64,{}",
            b64(&[0x89, b'P', b'N', b'G', 1, 2, 3, 4, 5])
        );
        let (n, notes) =
            node_from_value_noted(&json!({"$": "TextureDef", "image": bad}), None).unwrap();
        assert!(matches!(&n, TexNode::Leaf(s) if s.kind == Kind::MissingTexture));
        assert!(notes[0].contains("did not load"), "{notes:?}");
        // The marker samples as the checker the single leaf shows.
        let single = spec_from_def(&leaf, false).unwrap();
        let (x, y) = (0.3, 0.6);
        assert_eq!(
            sample_node(&build(&leaf), x, y),
            sample(&single, x, y),
            "same marker as a single leaf"
        );
    }

    #[test]
    fn a_jpeg_inside_a_tree_is_refused() {
        let jpeg = format!(
            "data:image/jpeg;base64,{}",
            b64(&[0xFF, 0xD8, 0xFF, 0xE0, 0, 0])
        );
        let e = node_from_value(
            &mix_of(
                json!(0),
                json!(1),
                json!({"$": "TextureDef", "image": jpeg}),
            ),
            None,
        )
        .unwrap_err();
        assert_eq!(
            e,
            "a JPEG image inside a composed texture is not supported yet; use a PNG"
        );
    }

    #[test]
    fn an_injected_decoder_reads_a_jpeg_leaf_and_a_decode_error_is_a_note() {
        let jpeg = format!(
            "data:image/jpeg;base64,{}",
            b64(&[0xFF, 0xD8, 0xFF, 0xE0, 0, 0])
        );
        let tree = mix_of(
            json!(0),
            json!(1),
            json!({"$": "TextureDef", "image": jpeg, "decode": "linear"}),
        );
        // A stand-in decoder: one white texel, whatever the bytes.
        let white = |_: &[u8]| {
            Ok(png::Decoded {
                w: 1,
                h: 1,
                rgb: vec![255, 255, 255],
            })
        };
        let built = node_from_value_with(&tree, None, Some(&white)).unwrap();
        close(
            sample_node(&built.node, 0.5, 0.5),
            [1.0; 3],
            1e-15,
            "white mask",
        );
        assert!(built.notes.is_empty() && built.digests.is_empty());
        // A decoder error is a note and the marker, as a bad PNG is.
        let refuse = |_: &[u8]| Err("truncated".to_string());
        let built = node_from_value_with(&tree, None, Some(&refuse)).unwrap();
        assert!(built.notes[0].contains("truncated"), "{:?}", built.notes);
    }

    #[test]
    fn a_path_image_records_the_digest_of_the_bytes_read() {
        let dir = std::env::temp_dir().join(format!("aitna_digest_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let bytes = png::encode_rgb8(1, 1, &[10, 20, 30]);
        std::fs::write(dir.join("m.png"), &bytes).unwrap();
        let leaf = json!({"$": "TextureDef", "image": "m.png", "decode": "linear"});
        let built =
            node_from_value_with(&mix_of(leaf.clone(), json!(0), leaf), Some(&dir), None).unwrap();
        let hex: String = crate::hash::sha256(&bytes)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        // One entry for a path used twice.
        assert_eq!(
            built.digests,
            vec![("m.png".to_string(), format!("sha256:{hex}"))]
        );
        assert_eq!(tree_leaves(&mix_of(json!(0), json!(1), json!(2))).len(), 0);
    }

    #[test]
    fn a_bad_tree_is_an_error_that_names_the_cause() {
        let e = node_from_value(
            &json!({"$": "TexOp", "op": "hadamard", "args": [0, 1]}),
            None,
        )
        .unwrap_err();
        assert!(e.contains("hadamard"), "{e}");
        let e =
            node_from_value(&json!({"$": "TexOp", "op": "mul", "args": [0]}), None).unwrap_err();
        assert!(e.contains("2 arguments"), "{e}");
        let e = node_from_value(
            &json!({"$": "TexOp", "op": "smoothstep", "args": [0.5, 0.3, 0.3]}),
            None,
        )
        .unwrap_err();
        assert!(e.contains("lo ≠ hi"), "{e}");
        let e =
            node_from_value(&json!({"$": "TexOp", "op": "mix", "args": [0, 1]}), None).unwrap_err();
        assert!(e.contains("3 arguments"), "{e}");
        assert!(node_from_value(&json!([1, 2]), None).is_err());
        assert!(node_from_value(&json!("grey"), None).is_err());
        assert!(node_from_value(&json!({"$": "Nope"}), None).is_err());
        let e = node_from_value(&image_leaf("gamma", "linear"), None).unwrap_err();
        assert!(e.contains("gamma"), "{e}");
        let e = node_from_value(&image_leaf("srgb", "cubic"), None).unwrap_err();
        assert!(e.contains("cubic"), "{e}");
        // A tree past the depth bound is refused, not a stack overflow.
        let mut deep = json!(0.5);
        for _ in 0..(MAX_TREE_DEPTH + 2) {
            deep = mix_of(json!(0), json!(1), deep);
        }
        assert!(node_from_value(&deep, None).unwrap_err().contains("deeper"));
    }

    #[test]
    fn bake_mr_nodes_packs_luminance_into_g_and_b() {
        let rough = build(&mix_of(json!(0.2), json!(0.8), json!(1.0)));
        let metal = build(&json!([1.0, 0.0, 0.0]));
        let img = bake_mr_nodes(Some(&rough), Some(&metal), 4);
        assert_eq!(&img.rgb[0..3], &[0, linear8(0.8), linear8(0.2126)]);
        let none = bake_mr_nodes(None, None, 4);
        assert_eq!(&none.rgb[0..3], &[0, 255, 255]);
    }
}
