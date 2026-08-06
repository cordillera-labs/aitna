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

use serde_json::Value;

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

/// The seven pattern kinds a `TextureDef` can name, plus the loud marker the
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
    /// False when the author gave no `colors:` and the pattern outputs its own
    /// grey factor — `noise` and `gradient` alone (`tex_info`'s `colors: null`).
    pub two_tone: bool,
    /// `range:` — the `[lo, hi]` remap the reference applies ONCE at the
    /// texture output.
    pub range: Option<(f64, f64)>,
}

/// Read a `TextureDef` wire record. Returns `None` for an image-backed texture
/// that LOADS: the raster then belongs to the image file, not to this module.
/// An image-backed texture that does NOT load returns the missing-texture
/// marker, because the reference shows the marker and not the image.
pub fn spec_from_def(t: &Value, image_loads: bool) -> Option<TexSpec> {
    let pitch = t.get("pitch").and_then(Value::as_f64).filter(|p| *p != 0.0);
    let scale = match pitch {
        Some(p) => 1.0 / p.max(1e-6),
        None => t.get("scale").and_then(Value::as_f64).unwrap_or(1.0).max(1e-4),
    };
    let colors: Vec<[f64; 3]> = t
        .get("colors")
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
            kind: Kind::MissingTexture,
            scale: 8.0,
            base: [1.0, 0.0, 1.0],
            accent: [0.03, 0.03, 0.03],
            two_tone: true,
            range,
        });
    }
    let kind = match t.get("pattern").and_then(Value::as_str).unwrap_or("checker") {
        "checker" | "" => Kind::Checker,
        "grid" => Kind::Grid,
        "dots" => Kind::Dots,
        "voronoi" => Kind::Voronoi,
        "wave" => Kind::Wave,
        "noise" => Kind::Noise,
        // gradient, and any unrecognised word, land here — the reference's
        // final `else` branch does the same.
        _ => Kind::Gradient,
    };
    Some(TexSpec { kind, scale, base, accent, two_tone, range })
}

// ---------------------------------------------------------------------------
// noise
// ---------------------------------------------------------------------------

/// An integer hash. Both the Rust rasterizer and the Python golden run THIS
/// arithmetic, so the two noise fields agree bit for bit and the gate grades
/// the pattern, not the pseudo-random source.
fn hash2(x: i32, y: i32) -> u32 {
    let mut h = (x as u32)
        .wrapping_mul(374_761_393)
        ^ (y as u32).wrapping_mul(668_265_263);
    h ^= h >> 13;
    h = h.wrapping_mul(1_274_126_177);
    h ^ (h >> 16)
}

fn rand01(x: i32, y: i32, salt: i32) -> f64 {
    hash2(x.wrapping_add(salt.wrapping_mul(7919)), y.wrapping_sub(salt.wrapping_mul(104_729))) as f64
        / 4_294_967_296.0
}

fn fade(t: f64) -> f64 {
    t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
}

/// Perlin gradient noise on the unit lattice, in `[-1, 1]`.
fn perlin(x: f64, y: f64) -> f64 {
    let xi = x.floor();
    let yi = y.floor();
    let (fx, fy) = (x - xi, y - yi);
    let (ix, iy) = (xi as i32, yi as i32);
    let grad = |cx: i32, cy: i32, dx: f64, dy: f64| {
        let a = rand01(cx, cy, 1) * std::f64::consts::TAU;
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
fn fbm(x: f64, y: f64) -> f64 {
    let mut sum = 0.0;
    let mut amp = 1.0;
    let mut norm = 0.0;
    let mut f = 1.0;
    for _ in 0..4 {
        sum += amp * perlin(x * f, y * f);
        norm += amp;
        amp *= 0.5;
        f *= 2.0;
    }
    (0.5 + 0.5 * sum / norm).clamp(0.0, 1.0)
}

/// Voronoi F1: the distance to the nearest feature point of the unit lattice,
/// each cell's point jittered by `randomness`.
fn voronoi_f1(x: f64, y: f64, randomness: f64) -> f64 {
    let (cx, cy) = (x.floor() as i32, y.floor() as i32);
    let mut best = f64::INFINITY;
    for dy in -1..=1 {
        for dx in -1..=1 {
            let (gx, gy) = (cx + dx, cy + dy);
            let px = gx as f64 + 0.5 + randomness * (rand01(gx, gy, 2) - 0.5);
            let py = gy as f64 + 0.5 + randomness * (rand01(gx, gy, 3) - 0.5);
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
/// Returns LINEAR RGB.
pub fn sample(spec: &TexSpec, x: f64, y: f64) -> [f64; 3] {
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
            let d = voronoi_f1(x * s, y * s, 0.35);
            mix3(spec.base, spec.accent, 1.0 - smoothstep(0.26, 0.34, d))
        }
        Kind::Voronoi => {
            let d = voronoi_f1(x * s, y * s, 1.0).clamp(0.0, 1.0);
            mix3(spec.base, spec.accent, d)
        }
        Kind::Wave => {
            let f = 0.5 + 0.5 * libm::sin(x * s * 20.0 / std::f64::consts::PI);
            mix3(spec.base, spec.accent, f.clamp(0.0, 1.0))
        }
        Kind::Noise => {
            let f = fbm(x * s, y * s);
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

/// Linear → sRGB, the transfer function glTF names for a colour texture.
pub fn srgb(c: f64) -> u8 {
    let c = c.clamp(0.0, 1.0);
    let v = if c <= 0.003_130_8 {
        12.92 * c
    } else {
        1.055 * libm::pow(c, 1.0 / 2.4) - 0.055
    };
    (v * 255.0 + 0.5) as u8
}

fn linear8(c: f64) -> u8 {
    (c.clamp(0.0, 1.0) * 255.0 + 0.5) as u8
}

/// The default raster size. 256 px carries a `scale: 36` band (the corpus
/// maximum on a decal) at 7 px a cell, and compresses to under 3 KiB.
pub const PX: u32 = 256;

/// Supersampling factor. 2×2 removes the stair-step a hard checker edge shows
/// at 7 px a cell, at 4× the sample count and no size cost.
const SS: u32 = 2;

/// Bake one unit cell of the pattern.
///
/// `color` picks the transfer function: a colour channel writes sRGB, a data
/// channel (roughness, metallic) writes linear, because glTF reads the two
/// differently and a mislabelled channel is a silent gamma error.
pub fn bake(spec: &TexSpec, px: u32, color: bool) -> Image {
    let mut rgb = Vec::with_capacity((px * px * 3) as usize);
    let n = (SS * SS) as f64;
    for j in 0..px {
        for i in 0..px {
            let mut acc = [0.0f64; 3];
            for sj in 0..SS {
                for si in 0..SS {
                    let x = (i as f64 + (si as f64 + 0.5) / SS as f64) / px as f64;
                    let y = (j as f64 + (sj as f64 + 0.5) / SS as f64) / px as f64;
                    let c = sample(spec, x, y);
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

/// The flush-decal COMPOSITE raster.
///
/// `render.py::build_decal_material` mixes the decal's BSDF over the host's with
/// the footprint mask as the factor. glTF has no shader graph, so the mix
/// happens here, at bake time, in the footprint's own coordinates: the image
/// spans `2 · DECAL_MARGIN` footprint half-widths, the mask carves the same
/// disc or quad `_fp_side` carves, and everything outside it is the HOST
/// colour. A CLAMP_TO_EDGE sampler then shows the host everywhere the decal
/// does not reach, which is what "zero-geometry decal" means.
///
/// `margin` is the caller's, so the mask lands on the same fraction of the
/// image the UV bake normalized by.
#[allow(clippy::too_many_arguments)]
pub fn bake_decal(
    is_disc: bool,
    hw: f64,
    hh: f64,
    margin: f64,
    decal: [f64; 3],
    pattern: Option<&TexSpec>,
    host: [f64; 3],
    px: u32,
) -> Image {
    // `_decal_mask_socket`'s feather: 1 % of the smaller half-width, so a hard
    // edge does not alias at bake resolution.
    let feather = (0.01 * hw.min(hh)).max(1e-4);
    let n = (SS * SS) as f64;
    let mut rgb = Vec::with_capacity((px * px * 3) as usize);
    for j in 0..px {
        for i in 0..px {
            let mut acc = [0.0f64; 3];
            for sj in 0..SS {
                for si in 0..SS {
                    let fx = (i as f64 + (si as f64 + 0.5) / SS as f64) / px as f64;
                    let fy = (j as f64 + (sj as f64 + 0.5) / SS as f64) / px as f64;
                    // back to the footprint's MODEL units, the space the UV
                    // bake measures in.
                    let u = (fx - 0.5) * 2.0 * hw * margin;
                    let v = (0.5 - fy) * 2.0 * hh * margin;
                    let mask = if is_disc {
                        let d = (u * u + v * v).sqrt();
                        1.0 - smoothstep(hw - feather, hw + feather, d)
                    } else {
                        (1.0 - smoothstep(hw - feather, hw + feather, u.abs()))
                            * (1.0 - smoothstep(hh - feather, hh + feather, v.abs()))
                    };
                    // The decal's own texture reads the SAME footprint
                    // coordinates the reference's `uv_mode="decal"` reads, in
                    // model units, so its scale means repeats per metre there.
                    let c = match pattern {
                        Some(p) => sample(p, u, v),
                        None => decal,
                    };
                    for k in 0..3 {
                        acc[k] += host[k] + (c[k] - host[k]) * mask;
                    }
                }
            }
            for c in acc {
                rgb.push(srgb(c / n));
            }
        }
    }
    Image { w: px, h: px, rgb }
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

/// An `image:` texture's own bytes, ready to ride in the GLB buffer, with the
/// glTF mime type.
///
/// glTF names PNG and JPEG as the two formats a viewer must read, so any other
/// format returns `None` and the material keeps its factor. The reference
/// accepts an external path OR an inline `data:` URI; a browser build resolves
/// only the second, because it has no file system.
pub fn embedded_image(spec: &str, base_dir: Option<&std::path::Path>) -> Option<(Vec<u8>, &'static str)> {
    let (bytes, hint) = if let Some(rest) = spec.strip_prefix("data:") {
        let (header, b64) = rest.split_once(',')?;
        (b64_decode(b64)?, header.split(';').next().unwrap_or("").to_string())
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
/// triangle normal is most parallel to, and drops that component. The result is
/// one `(u, v)` per triangle CORNER, so a triangle on the `+x` wall and a
/// triangle on the `+z` cap can disagree at the vertex they share. A per-vertex
/// UV cannot express that disagreement, which is why the GLB writer un-indexes
/// a textured part.
///
/// Blender BLENDS the three projections over a small angular band; this picks
/// one. The seam a hard pick leaves sits exactly on the box edge, where the
/// blend is 50/50 and the geometry creases anyway.
pub fn box_uv(pos: &[[f64; 3]], tris: &[[u32; 3]]) -> Vec<[f64; 2]> {
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for p in pos {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    let span = [hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]];
    let gen = |p: &[f64; 3]| -> [f64; 3] {
        let mut g = [0.5; 3];
        for k in 0..3 {
            if span[k] > 1e-12 {
                g[k] = (p[k] - lo[k]) / span[k];
            }
        }
        g
    };
    let mut out = Vec::with_capacity(tris.len() * 3);
    for t in tris {
        let (a, b, c) = (
            pos[t[0] as usize],
            pos[t[1] as usize],
            pos[t[2] as usize],
        );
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
            let g = gen(&v);
            out.push(match axis {
                0 => [g[1], g[2]],
                1 => [g[0], g[2]],
                _ => [g[0], g[1]],
            });
        }
    }
    out
}

/// The packed metallic-roughness raster glTF asks for: roughness in G, metallic
/// in B, R unused.
///
/// A channel with no texture writes 1.0, so its FACTOR carries the authored
/// scalar and the product is right either way. Both channels are data, not
/// colour, so the image stays linear.
///
/// Blender reads a Colour into a scalar socket as the mean of its components.
/// That mean is what a two-tone pattern means on `roughness:`, so the bake
/// takes it here too.
pub fn bake_mr(rough: Option<&TexSpec>, metal: Option<&TexSpec>, px: u32) -> Image {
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
                    let mean = |s: &TexSpec| {
                        let c = sample(s, x, y);
                        (c[0] + c[1] + c[2]) / 3.0
                    };
                    g += rough.map(mean).unwrap_or(1.0);
                    b += metal.map(mean).unwrap_or(1.0);
                }
            }
            rgb.push(0);
            rgb.push(linear8(g / n));
            rgb.push(linear8(b / n));
        }
    }
    Image { w: px, h: px, rgb }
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
    use super::*;
    use serde_json::json;

    fn spec(pat: &str, scale: f64) -> TexSpec {
        spec_from_def(&json!({"pattern": pat, "scale": scale, "colors": []}), false).unwrap()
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
        assert_eq!(sample(&s, 0.001, 0.125), s.accent, "mortar at the cell edge");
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
                    "colors": [[0.0, 0.0, 0.0], [1.0, 1.0, 1.0]]}),
            false,
        )
        .unwrap();
        assert!(sample(&s, 0.01, 0.5)[0] < 0.05);
        assert!(sample(&s, 0.99, 0.5)[0] > 0.95);
    }

    #[test]
    fn range_remaps_the_output_once() {
        let s = spec_from_def(
            &json!({"pattern": "checker", "scale": 2.0, "colors": [],
                    "range": [0.3, 0.6]}),
            false,
        )
        .unwrap();
        for c in sample(&s, 0.1, 0.1) {
            assert!((0.3..=0.6).contains(&c), "every component sits inside range");
        }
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
        let img = bake(&spec("checker", 4.0), 32, true);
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

    #[test]
    fn the_flow_band_peaks_where_the_author_put_it() {
        let img = bake_flow(0.25, 0.2, 64);
        let at = |u: f64| img.rgb[3 * ((u * 64.0) as usize)] as u32;
        assert!(at(0.25) > at(0.75), "the pulse sits at flow, not opposite it");
        assert!(at(0.75) > 0, "the ambient wire never goes fully dark");
    }
}
