//! The texture trees of a material as a FRAGMENT SHADER, for the live viewport.
//!
//! A `TextureDef` is a function of a surface sample. The GLB writer bakes that
//! function to a raster, because glTF has no shader graph. The direct viewport
//! has one, so it evaluates the same tree for each pixel and bakes nothing.
//!
//! The DEFINITION is [`crate::texbake`]: this module writes the tree, and
//! `patterns.glsl` holds each kernel in the same arithmetic. Two gates hold them
//! equal: the fixture test at the end of this file writes the values of
//! `texbake`, and `ide/test/browser/shader-kernels.test.mjs` compares the shader
//! with them.
//!
//! The text of a shader depends on the SHAPE of the trees only. Each number is
//! a uniform, so an edit to a colour, a pitch or a threshold compiles no
//! shader. [`lower`] answers `None` for a tree with no shader form, and the
//! caller then bakes it.

use std::cell::RefCell;
use std::collections::HashMap;
use std::fmt::Write;

use crate::tape;
use crate::texbake::{
    luminance, sample_node_at, Kind, Sample, SolidAt, TexNode, TexSpec, BUMP_RELIEF_M,
};

/// The kernels in GLSL. One copy goes before the text of each [`Lowered`].
pub const KERNELS: &str = concat!(include_str!("../math/noise.glsl"), include_str!("patterns.glsl"));

/// The most work of one material, in quarters of a leaf ([`work`]). A larger material is
/// slower to draw than to bake, so it takes the bake.
pub const MAX_WORK: usize = 4 * 12;

/// The most uniform vectors of one material. WebGL 2 promises 224 to a fragment shader, and
/// the standard material reads some of them.
pub const MAX_CONSTANTS: usize = 144;

/// The work of one leaf, in quarters of a leaf. A `wave`, a `gradient` and `rings` are one
/// function of one number. The other kinds read four octaves or a block of cells.
fn work(kind: Kind) -> usize {
    match kind {
        Kind::Wave | Kind::Gradient | Kind::Rings => 1,
        _ => 4,
    }
}

/// The largest kernel coordinate that a float32 holds to 1/256 of a cell. A
/// leaf with more cells across its part takes the bake.
pub const MAX_CELLS: f64 = 32_768.0;

/// The coordinate that a channel reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Reading {
    /// The texture-space position: metres for a `pitch:` leaf, the bounding box
    /// as `[0, 1]³` for a `scale:` leaf (`texbake::solid_coord`).
    Solid,
    /// The glTF UV set of this number, repeated over the unit cell as the
    /// sampler of a baked tile repeats it.
    Tile(u8),
    /// The same with no repeat, for a `gradient` alone.
    Clamp(u8),
}

/// The channels of a material, in the order of the shader outputs.
pub const CHANNELS: [&str; 5] = ["base_colour", "roughness", "metallic", "emission", "normal"];

/// A material as a shader: the text and its numbers.
#[derive(Clone, Debug, PartialEq)]
pub struct Lowered {
    /// `aitnaSurface` and `aitnaHeight`, with one `#define` for each channel.
    pub glsl: String,
    /// The uniform `aitnaK`.
    pub constants: Vec<[f32; 4]>,
    /// The coordinates the text reads: `P`, `G`, and `U0` to `U3`.
    pub inputs: Vec<String>,
    /// The nodes of `constants` on the tape that ran, 0 for a number that no param
    /// reaches ([`crate::link`]). Empty when no tape ran.
    pub nodes: Vec<[u32; 4]>,
}

/// A value in the shader text: its variable, and the variables that hold the
/// pixel width in cells of each leaf below it.
#[derive(Clone)]
struct Var {
    name: String,
    widths: Vec<String>,
}

#[derive(Default)]
struct Writer {
    /// The leaves: `w<n>` is the pixel in the cells of a leaf, and `g<n>` its value.
    /// With taps, `f<n>` is its core and `x<n>`, `y<n>` the change over the pixel.
    fields: String,
    /// The value `g<n>` of each leaf at one tap.
    shapes: String,
    /// The operations on them.
    body: String,
    /// Whether this function takes the mean of its taps.
    taps: bool,
    constants: Vec<[f32; 4]>,
    nodes: Vec<[u32; 4]>,
    inputs: std::collections::BTreeSet<String>,
    leaves: usize,
    /// The sum of the [`work`] of the leaves.
    work: usize,
    vars: usize,
    /// The variable of each tree that this function has already written. Two
    /// channels that share a mask evaluate it once.
    memo: HashMap<String, Var>,
}

/// Whether an operation of the tree is not linear.
fn bends(n: &TexNode) -> bool {
    matches!(n, TexNode::Smoothstep(..) | TexNode::Clamp(..)) || n.children().into_iter().any(bends)
}

/// The mean of the field of the two cell kernels: `(tile, solid)`, as `patterns.glsl`
/// has them.
const VORONOI_MEAN: (&str, &str) = ("0.4294", "0.5209");
const DOTS_MEAN: (&str, &str) = ("0.2853", "0.1118");

fn is_zero(n: &TexNode) -> bool {
    matches!(n, TexNode::Const(c) if c.iter().all(|x| !tape::above(*x, 0.0) && *x == 0.0))
}

fn kernel(kind: Kind) -> Option<&'static str> {
    Some(match kind {
        Kind::Checker => "aitnaChecker",
        Kind::Grid => "aitnaGrid",
        Kind::Dots => "aitnaDots",
        Kind::Voronoi => "aitnaVoronoi",
        Kind::Wave => "aitnaWave",
        Kind::Noise => "aitnaNoise",
        Kind::Gradient => "aitnaGradient",
        Kind::Rings => "aitnaSaw",
        // the marker of a broken image: the bake reports it
        Kind::MissingTexture => return None,
    })
}

impl Writer {
    /// The text of one function from the leaves, the operations and `tail`, which adds
    /// each result to its output. `outs` names the outputs and their zeros.
    fn function(&mut self, tail: &str, outs: &[(&str, &str)]) -> String {
        let mut text = std::mem::take(&mut self.fields);
        let shapes = std::mem::take(&mut self.shapes);
        let body = std::mem::take(&mut self.body);
        for (out, zero) in outs {
            let _ = writeln!(text, "  {out} = {zero};");
        }
        if !std::mem::take(&mut self.taps) {
            return text + &body + tail;
        }
        let _ = write!(
            text,
            "  for (int i = 0; i < AITNA_TAPS; i++) {{\n  vec2 o = aitnaTap(i);\n\
             {shapes}{body}{tail}  }}\n"
        );
        for (out, _) in outs {
            let _ = writeln!(text, "  {out} /= float(AITNA_TAPS);");
        }
        text
    }

    fn constant(&mut self, v: [f64; 4]) -> String {
        self.constants.push(v.map(|x| x as f32));
        if tape::active() {
            self.nodes.push(v.map(tape::node_of));
        }
        format!("aitnaK[{}]", self.constants.len() - 1)
    }

    fn var(&mut self, value: &str, widths: Vec<String>) -> Var {
        let name = format!("n{}", self.vars);
        self.vars += 1;
        let _ = writeln!(self.body, "  vec3 {name} = {value};");
        Var { name, widths }
    }

    /// The `phase` of a leaf, as a number that the leaf can read: one value for the pixel,
    /// written before the leaves. It is smooth, so the taps do not take it apart.
    fn phase(&mut self, n: &TexNode, at: Reading) -> Option<String> {
        let (taps, body, shapes, memo) = (
            std::mem::take(&mut self.taps),
            std::mem::take(&mut self.body),
            std::mem::take(&mut self.shapes),
            std::mem::take(&mut self.memo),
        );
        let v = self.node(n, at);
        let own = std::mem::replace(&mut self.body, body);
        (self.taps, self.shapes, self.memo) = (taps, shapes, memo);
        self.fields.push_str(&own);
        Some(format!("aitnaLum({})", v?.name))
    }

    fn leaf(&mut self, s: &TexSpec, at: Reading, phase: Option<&TexNode>) -> Option<Var> {
        let phase = match phase {
            Some(n) => Some(self.phase(n, at)?),
            None => None,
        };
        self.leaves += 1;
        self.work += work(s.kind);
        let f = kernel(s.kind)?;
        let (lo, hi) = s.range.unwrap_or((0.0, 1.0));
        // With no `colours:` a `noise`, a `gradient` or `rings` gives its own field `f`,
        // which is `mix(0, 1, f)`.
        let own = !s.two_tone && matches!(s.kind, Kind::Noise | Kind::Gradient | Kind::Rings);
        let (a, b) = if own {
            ([0.0; 3], [1.0; 3])
        } else {
            (s.base, s.accent)
        };
        // the cells in one unit of the input: of the axis that a banded kind reads, or the most
        let cells = match s.kind {
            _ if at != Reading::Solid => s.scale,
            Kind::Wave | Kind::Gradient => tape::div(s.scale, s.stretch),
            Kind::Rings => s.scale,
            _ => tape::mul(s.scale, tape::max(tape::div(1.0, s.stretch), 1.0)),
        };
        let a = self.constant([a[0], a[1], a[2], cells]);
        let b = self.constant([b[0], b[1], b[2], f64::from(s.period)]);
        let r = self.constant([lo, hi, 0.0, 0.0]);
        // The coordinate, and how it changes over a pixel. The change comes from the
        // coordinate with no repeat, because the repeat has a jump.
        // The rows of a frame hold the scale, so the coordinate is ready.
        let mut ready = false;
        let mut along = String::from("N.yzx");
        let (q, dq, input, flat) = match at {
            Reading::Solid if s.axes().is_some() => {
                let (c, axes) = s.axes()?;
                // the extent of the box along a turned axis belongs to the part, not to the
                // material
                if !s.metric && s.frame.is_some() {
                    return None;
                }
                let k = [s.scale, s.scale, tape::div(s.scale, s.stretch)];
                let rows = [0, 1, 2].map(|i| {
                    let a = axes[i].map(|x| tape::mul(x, k[i]));
                    let [x, y, z] = [0, 1, 2].map(|j| tape::mul(a[j], c[j]));
                    let w = tape::neg(tape::add(tape::add(x, y), z));
                    self.constant([a[0], a[1], a[2], w])
                });
                ready = true;
                let n = rows.iter().map(|r| format!("dot(normalize({r}.xyz), N)")).collect::<Vec<_>>();
                along = format!("vec3({})", n.join(", "));
                let i = if s.metric { "P" } else { "G" };
                let at = |v: String| {
                    let d = rows.iter().map(|r| format!("dot({r}, {v})")).collect::<Vec<_>>();
                    format!("vec3({})", d.join(", "))
                };
                (at(format!("vec4({i}, 1.0)")), at(format!("vec4(D({i}), 0.0)")), i.into(), false)
            }
            Reading::Solid => {
                let i = if s.metric { "P" } else { "G" };
                (format!("{i}.yzx"), format!("D({i}.yzx)"), i.into(), false)
            }
            // glTF's V runs down the image, and a kernel reads V up
            Reading::Tile(k) | Reading::Clamp(k) => {
                let uv = format!("vec2(U{k}.x, 1.0 - U{k}.y)");
                let q = match at {
                    Reading::Tile(_) => format!("fract({uv})"),
                    _ => format!("clamp({uv}, 0.0, 1.0)"),
                };
                (q, format!("D({uv})"), format!("U{k}"), true)
            }
        };
        let n = self.leaves - 1;
        let w = format!("w{n}");
        // `texbake::on_flat_face`: the rows of a frame hold its axes, times a scale
        let on_face = at == Reading::Solid && matches!(s.kind, Kind::Checker | Kind::Grid | Kind::Dots);
        let _ = writeln!(
            self.fields,
            "  float {w} = aitnaMax(aitnaW{input}) * {a}.w;"
        );
        self.inputs.insert(input);
        let (q, dq) = match ready {
            true => (q, dq),
            false => (format!("{q} * {a}.w"), format!("{dq} * {a}.w")),
        };
        let q = if on_face {
            self.inputs.insert("N".into());
            format!("aitnaFlat({q}, {along})")
        } else {
            q
        };
        // the one number that a banded kind reads, with its phase
        let banded = |p: &str| match (s.kind, &phase) {
            (Kind::Rings, None) => format!("aitnaRadius({q}, {a}.w)"),
            (Kind::Rings, Some(_)) => format!("aitnaRadius({q}, {a}.w) + {p}"),
            _ => format!("aitnaAxis({q}) + {p} / AITNA_WAVE_CYCLES"),
        };
        if let Some(p) = &phase {
            let _ = writeln!(self.fields, "  float p{n} = {p};");
        }
        let p = format!("p{n}");
        if self.taps {
            // `(core, its change, shape)`; `None` is the difference of the core
            let mean = |tile: &'static str, solid: &'static str| if flat { tile } else { solid };
            let near = |r: &str| format!("aitnaNear({q}, {r}, int({b}.w))");
            let cells = (format!("aitnaCells({q})"), Some(format!("aitnaPad({dq})")));
            let axis = match &phase {
                Some(_) => (
                    banded(&p),
                    Some(format!("aitnaAxis({dq}) + D({p}) / AITNA_WAVE_CYCLES")),
                ),
                None => (format!("aitnaAxis({q})"), Some(format!("aitnaAxis({dq})"))),
            };
            let ((core, change), shape) = match s.kind {
                Kind::Checker => (cells, format!("aitnaCheckerShape(@, {w})")),
                Kind::Grid => (cells, format!("aitnaGridShape(@, {w})")),
                Kind::Dots => (
                    (near("0.35"), None),
                    format!("aitnaDotsShape(@, {w}, {})", mean(DOTS_MEAN.0, DOTS_MEAN.1)),
                ),
                Kind::Voronoi => (
                    (near("1.0"), None),
                    format!(
                        "aitnaVoronoiShape(@, {w}, {})",
                        mean(VORONOI_MEAN.0, VORONOI_MEAN.1)
                    ),
                ),
                Kind::Wave => (
                    axis,
                    format!("aitnaWaveShape{}(@, {w})", if flat { 2 } else { 3 }),
                ),
                Kind::Gradient => (axis, "aitnaClampShape(@)".into()),
                Kind::Rings => ((banded(&p), None), format!("aitnaSaw(@, aitnaEdge({w}))")),
                Kind::Noise => (
                    (format!("{f}({q}, {w}, int({b}.w))"), None),
                    "aitnaClampShape(@)".into(),
                ),
                Kind::MissingTexture => return None,
            };
            let ty = match s.kind {
                Kind::Checker | Kind::Grid => "vec3",
                _ => "float",
            };
            let change = change.unwrap_or_else(|| format!("D(f{n})"));
            let along = |d: &str| change.replace("D(", d);
            let _ = writeln!(
                self.fields,
                "  {ty} f{n} = {core}, x{n} = {}, y{n} = {};",
                along("AITNA_DX("),
                along("AITNA_DY(")
            );
            let core = format!("f{n} + x{n} * o.x + y{n} * o.y");
            let _ = writeln!(self.shapes, "  float g{n} = {};", shape.replace('@', &core));
        } else {
            let value = match (s.kind, &phase) {
                (Kind::Rings, _) => format!("{f}({}, {w})", banded(&p)),
                (_, Some(_)) => {
                    format!("aitnaWaveShape{}({}, {w})", if flat { 2 } else { 3 }, banded(&p))
                }
                (_, None) => format!("{f}({q}, {w}, int({b}.w))"),
            };
            let _ = writeln!(self.fields, "  float g{n} = {value};");
        }
        let v = format!("aitnaTone(g{n}, {a}, {b}, {r})");
        // a ramp has no cell that a pixel can lose
        let w = if s.kind == Kind::Gradient {
            "0.0".into()
        } else {
            w
        };
        Some(self.var(&v, vec![w]))
    }

    fn node(&mut self, n: &TexNode, at: Reading) -> Option<Var> {
        let key = format!("{at:?}{n:?}");
        if let Some(v) = self.memo.get(&key) {
            return Some(v.clone());
        }
        let v = match n {
            TexNode::Const(c) => {
                let k = self.constant([c[0], c[1], c[2], 0.0]);
                self.var(&format!("{k}.rgb"), Vec::new())
            }
            TexNode::Leaf(s) => self.leaf(s, at, None)?,
            TexNode::Phase(leaf, by) => match &**leaf {
                TexNode::Leaf(s) => self.leaf(s, at, Some(by))?,
                _ => return None,
            },
            // the image needs a sampler and its own file: it bakes
            TexNode::Image(..) => return None,
            TexNode::Mix(a, b, m) => {
                let (a, b, m) = (self.node(a, at)?, self.node(b, at)?, self.node(m, at)?);
                let v = format!("mix({}, {}, aitnaLum({}))", a.name, b.name, m.name);
                self.var(&v, [a.widths, b.widths, m.widths].concat())
            }
            // An author turns a leaf off with a factor 0. It must not cost its kernel.
            TexNode::Mul(a, b) if is_zero(a) || is_zero(b) => {
                self.node(&TexNode::Const([0.0; 3]), at)?
            }
            TexNode::Mul(a, b) | TexNode::Add(a, b) | TexNode::Sub(a, b) => {
                let op = match n {
                    TexNode::Mul(..) => '*',
                    TexNode::Add(..) => '+',
                    _ => '-',
                };
                let (a, b) = (self.node(a, at)?, self.node(b, at)?);
                self.var(
                    &format!("{} {op} {}", a.name, b.name),
                    [a.widths, b.widths].concat(),
                )
            }
            TexNode::Remap(t, lo, hi) => {
                let t = self.node(t, at)?;
                let k = self.constant([*lo, *hi, 0.0, 0.0]);
                let v = format!("{k}.x + ({k}.y - {k}.x) * {}", t.name);
                self.var(&v, t.widths)
            }
            // The two operations that are not linear. The mean of `f(t)` is not
            // `f` of the mean of `t`, so each one fades to its OWN mean when a
            // pixel holds a full cell of its slowest leaf.
            TexNode::Smoothstep(t, lo, hi) | TexNode::Clamp(t, lo, hi) => {
                let inner = t;
                let t = self.node(inner, at)?;
                let step = matches!(n, TexNode::Smoothstep(..));
                let mean = tape::mean(step, *lo, *hi, || luminances(inner, at));
                let k = self.constant([*lo, *hi, mean.unwrap_or_else(|| mean_of(n, at)), 0.0]);
                let l = format!("aitnaLum({})", t.name);
                let v = match n {
                    TexNode::Smoothstep(..) => format!("aitnaStep({l}, {k}.x, {k}.y)"),
                    _ => format!("min(max({l}, {k}.x), {k}.y)"),
                };
                let w = t.widths.iter().skip(1).fold(
                    t.widths.first().cloned().unwrap_or_else(|| "0.0".into()),
                    |acc, w| format!("min({acc}, {w})"),
                );
                self.var(&format!("aitnaFade(vec3({v}), {k}.z, {w})"), t.widths)
            }
        };
        // Two constants that are equal by chance are two uniforms. With one, a slider that moves
        // one of them would change the text of the shader.
        if !matches!(n, TexNode::Const(_)) {
            self.memo.insert(key, v.clone());
        }
        Some(v)
    }
}

/// The mean luminance of a tree over a domain of many cells: 256 points of a
/// Halton sequence. A `scale:` leaf reads the whole bounding box.
fn mean_of(n: &TexNode, at: Reading) -> f64 {
    let all = luminances(n, at);
    all.iter().sum::<f64>() / all.len() as f64
}

thread_local! {
    /// The luminances of each tree, while [`keep_means`] runs.
    static MEANS: RefCell<Option<HashMap<String, Vec<f64>>>> = const { RefCell::new(None) };
}

/// Run `f`, which lowers the same trees many times, and take the samples of each tree once.
pub fn keep_means<T>(f: impl FnOnce() -> T) -> T {
    /// Forgets the samples on a panic too.
    struct Stop;
    impl Drop for Stop {
        fn drop(&mut self) {
            MEANS.with(|m| m.borrow_mut().take());
        }
    }
    let _stop = Stop;
    MEANS.with(|m| *m.borrow_mut() = Some(HashMap::new()));
    f()
}

/// The luminance of the tree at each point of [`mean_of`].
fn luminances(n: &TexNode, at: Reading) -> Vec<f64> {
    if MEANS.with(|m| m.borrow().is_none()) {
        return sampled(n, at);
    }
    let key = format!("{at:?}{n:?}");
    if let Some(v) = MEANS.with(|m| m.borrow().as_ref()?.get(&key).cloned()) {
        return v;
    }
    let v = sampled(n, at);
    MEANS.with(|m| m.borrow_mut().as_mut().map(|m| m.insert(key, v.clone())));
    v
}

fn sampled(n: &TexNode, at: Reading) -> Vec<f64> {
    fn slowest(n: &TexNode) -> f64 {
        let own = match n {
            TexNode::Leaf(s) if s.metric => s.scale,
            _ => f64::INFINITY,
        };
        n.children().into_iter().map(slowest).fold(own, f64::min)
    }
    let halton = |mut i: usize, base: usize| {
        let (mut f, mut r) = (1.0, 0.0);
        while i > 0 {
            f /= base as f64;
            r += f * (i % base) as f64;
            i /= base;
        }
        r
    };
    let cell = slowest(n);
    let side = if cell.is_finite() { 64.0 / cell } else { 1.0 };
    const N: usize = 256;
    (1..=N)
        .map(|i| {
            let h = [halton(i, 2), halton(i, 3), halton(i, 5)];
            let s = Sample {
                uv: [h[0], h[1]],
                puv: [h[0], h[1]],
                solid: (at == Reading::Solid).then(|| SolidAt {
                    p: h.map(|v| v * side),
                    lo: [0.0; 3],
                    span: [side; 3],
                    n: [0.0; 3],
                    mark: false,
                }),
            };
            luminance(sample_node_at(n, &s))
        })
        .collect()
}

/// The shader of a material, from `(channel, tree, reading)`: a channel of
/// [`CHANNELS`] whose tree has a leaf. `None` when a tree has no shader form.
pub fn lower(channels: &[(&str, &TexNode, Reading)]) -> Option<Lowered> {
    let mut w = Writer::default();
    let mut defines = String::new();
    let mut tail = String::new();
    let mut outs = Vec::new();
    w.taps = (channels.iter()).any(|(k, tree, _)| *k != "normal" && bends(tree));
    for (key, out, scalar) in [
        ("base_colour", "base", false),
        ("emission", "glow", false),
        ("roughness", "rough", true),
        ("metallic", "metal", true),
    ] {
        let Some((_, tree, at)) = channels.iter().find(|(k, ..)| *k == key) else {
            continue;
        };
        let v = w.node(tree, *at)?.name;
        let _ = writeln!(defines, "#define AITNA_{}", key.to_uppercase());
        // a raster holds [0, 1], so the shader gives the same range
        let _ = if scalar {
            writeln!(tail, "  {out} += clamp(aitnaLum({v}), 0.0, 1.0);")
        } else {
            writeln!(tail, "  {out} += clamp({v}, 0.0, 1.0);")
        };
        outs.push((out, if scalar { "0.0" } else { "vec3(0.0)" }));
    }
    let surface = w.function(&tail, &outs);
    w.memo.clear();
    let mut height = String::new();
    if let Some((_, tree, at)) = channels.iter().find(|(k, ..)| *k == "normal") {
        let v = w.node(tree, *at)?.name;
        let _ = writeln!(
            defines,
            "#define AITNA_NORMAL\nconst float AITNA_RELIEF = {BUMP_RELIEF_M:?};"
        );
        // The caller takes the height at five points of the pixel, so one tap serves.
        height = w.function(&format!("  h += aitnaLum({v});\n"), &[]);
    }
    if w.work == 0 || w.work > MAX_WORK || w.constants.len() > MAX_CONSTANTS {
        return None;
    }
    const AT: &str = "vec3 P, vec3 G, vec3 N, vec2 U0, vec2 U1, vec2 U2, vec2 U3";
    let mut glsl = defines;
    let _ = writeln!(glsl, "uniform vec4 aitnaK[{}];", w.constants.len());
    if !outs.is_empty() {
        let _ = write!(
            glsl,
            "void aitnaSurface({AT}, inout vec3 base, inout vec3 glow, inout float rough, \
             inout float metal) {{\n{surface}}}\n"
        );
    }
    if !height.is_empty() {
        let _ = write!(
            glsl,
            "float aitnaHeight({AT}) {{\n  float h = 0.0;\n{height}  return h;\n}}\n"
        );
    }
    Some(Lowered {
        glsl,
        constants: w.constants,
        nodes: w.nodes,
        inputs: w.inputs.into_iter().collect(),
    })
}

/// Whether a float32 holds the kernel coordinate of each leaf of `n` on a part
/// of texture-space box `lo` + `span` ([`MAX_CELLS`]).
pub fn fits(n: &TexNode, lo: [f64; 3], span: [f64; 3]) -> bool {
    let own = match n {
        TexNode::Leaf(s) => {
            let far = if s.metric {
                (0..3).fold(0.0f64, |m, k| {
                    m.max(lo[k].abs()).max((lo[k] + span[k]).abs())
                })
            } else {
                1.0
            };
            let turned = s.axes().map_or(far, |(c, _)| {
                // the length of the vector from the origin of the frame, at most
                let o = if s.metric { norm(c) } else { 0.0 };
                far * 3f64.sqrt() + o
            });
            turned * s.scale * (1.0 / s.stretch).max(1.0) <= MAX_CELLS
        }
        _ => true,
    };
    own && n.children().into_iter().all(|c| fits(c, lo, span))
}

fn norm(v: [f64; 3]) -> f64 {
    v.iter().map(|x| x * x).sum::<f64>().sqrt()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::texbake::{node_from_value, spec_from_def};
    use serde_json::{json, Value};

    fn leaf(pattern: &str, more: Value) -> Value {
        let mut v = json!({"$": "TextureDef", "pattern": pattern});
        for (k, x) in more.as_object().into_iter().flatten() {
            v[k] = x.clone();
        }
        v
    }

    fn op(op: &str, args: &[Value]) -> Value {
        json!({"$": "TexOp", "op": op, "args": args})
    }

    /// The cases of the fixture: every kernel in each reading, every operation,
    /// and the composed materials of the corpus.
    fn cases() -> Vec<(String, TexNode, Reading)> {
        let mut out = Vec::new();
        let tones = json!({"scale": 5.3, "colours": [[0.8, 0.2, 0.1], [0.05, 0.3, 0.6]]});
        let metric = json!({"pitch": 0.037, "range": [0.2, 0.9]});
        for p in [
            "checker", "grid", "dots", "voronoi", "wave", "noise", "gradient", "rings",
        ] {
            for (word, more) in [("scale", &tones), ("pitch", &metric)] {
                let def = leaf(p, more.clone());
                let solid = node_from_value(&def, None).unwrap();
                out.push((format!("{p} {word} solid"), solid, Reading::Solid));
                let tile = spec_from_def(&def, false).unwrap().for_chart();
                out.push((
                    format!("{p} {word} tile"),
                    TexNode::Leaf(tile),
                    Reading::Tile(0),
                ));
            }
        }
        // a turned frame, a stretch, and a field that moves the bands (ruled 2026-12-29)
        let (h, t) = (0.5f64.sqrt(), (1.0f64 / 3.0).sqrt());
        let frame = json!([[0.03, -0.1, 0.2], [t, t, t], [h, -h, 0.0]]);
        let wander = leaf("noise", json!({"pitch": 0.3, "stretch": 4.0, "frame": frame}));
        for (name, def) in [
            ("noise framed", leaf("noise", json!({"pitch": 0.037, "stretch": 9.0, "frame": frame}))),
            ("noise squashed", leaf("noise", json!({"scale": 3.1, "stretch": 0.4}))),
            ("checker stretched", leaf("checker", json!({"scale": 4.3, "stretch": 2.5}))),
            ("wave framed", leaf("wave", json!({"pitch": 0.05, "frame": frame}))),
            ("rings framed", leaf("rings", json!({"pitch": 0.05, "frame": frame}))),
        ] {
            out.push((name.into(), node_from_value(&def, None).unwrap(), Reading::Solid));
        }
        for p in ["wave", "rings"] {
            let bands = leaf(p, json!({"pitch": 0.05, "frame": frame}));
            let v = op("phase", &[bands, op("mul", &[json!(1.6), wander.clone()])]);
            let cut = op("smoothstep", &[v.clone(), json!(0.35), json!(0.9)]);
            for (name, v) in [("phased", v), ("phased cut", cut)] {
                out.push((format!("{p} {name}"), node_from_value(&v, None).unwrap(), Reading::Solid));
            }
            let flat = op("phase", &[leaf(p, json!({"scale": 4.0})), leaf("noise", json!({"scale": 3.0}))]);
            let node = node_from_value(&flat, None).unwrap().for_chart();
            out.push((format!("{p} phased tile"), node, Reading::Tile(0)));
        }
        let noise = leaf("noise", json!({"pitch": 0.05}));
        let wave = leaf("wave", json!({"pitch": 0.012}));
        let dots = leaf("dots", json!({"pitch": 0.03}));
        let mask = op("smoothstep", &[noise.clone(), json!(0.45), json!(0.55)]);
        let blend = op(
            "add",
            &[
                op("mul", &[json!(0.6), wave.clone()]),
                op("mul", &[json!(0.4), dots.clone()]),
            ],
        );
        let (red, grey) = (json!([0.6, 0.1, 0.05]), json!([0.4, 0.4, 0.42]));
        // the livery of `night_runner`: two cuts of one field, 0.02 apart, with a colour
        // between them that covers almost no area
        let cut = |lo: f64| op("smoothstep", &[dots.clone(), json!(lo), json!(lo + 0.02)]);
        let body = op("mix", &[red.clone(), json!([0.0, 1.0, 1.0]), cut(0.4)]);
        let livery = op("mix", &[body, json!([0.02, 0.01, 0.03]), cut(0.42)]);
        for (name, v) in [
            ("mix", op("mix", &[red.clone(), grey.clone(), mask.clone()])),
            ("mix leaves", op("mix", &[red, dots, noise.clone()])),
            ("livery", livery),
            ("mul", op("mul", &[wave.clone(), mask.clone()])),
            ("add", blend.clone()),
            ("sub", op("sub", &[json!(0.9), mask])),
            (
                "clamp",
                op("clamp", &[noise.clone(), json!(0.4), json!(0.6)]),
            ),
            // the same bounds the wrong way round
            (
                "clamp down",
                op("clamp", &[noise.clone(), json!(0.6), json!(0.4)]),
            ),
            (
                "step down",
                op("smoothstep", &[blend, json!(0.7), json!(0.3)]),
            ),
            ("remap", op("remap", &[noise, json!(0.3), json!(0.5)])),
        ] {
            let node = node_from_value(&v, None).unwrap();
            out.push((format!("{name} tile"), node.for_chart(), Reading::Tile(0)));
            out.push((format!("{name} solid"), node, Reading::Solid));
        }
        out
    }

    /// `ide/test/shader/kernels.json`: the text of each case, and the values of
    /// `texbake` at points that a float32 holds. The browser test evaluates the
    /// text at the same points. A point next to an edge is left out: a float32
    /// can fall on the other side of it, and both sides are right there.
    fn fixture() -> Value {
        const LO: [f64; 3] = [-0.7, 0.2, -0.1];
        const SPAN: [f64; 3] = [1.5, 0.8, 0.4];
        let mut state = 0x9e37_79b9u32;
        let mut rand = || {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            f64::from((state >> 8) as f32 / (1u32 << 24) as f32)
        };
        let cases: Vec<Value> = cases()
            .into_iter()
            .map(|(name, node, at)| {
                let low = lower(&[("base_colour", &node, at), ("normal", &node, at)])
                    .expect("each case has a shader form");
                let value = |g: [f64; 3], p: [f64; 3], uv: [f64; 2], n: [f64; 3]| {
                    let s = Sample {
                        uv,
                        puv: [uv[0].rem_euclid(1.0), (1.0 - uv[1]).rem_euclid(1.0)],
                        solid: (at == Reading::Solid).then_some(SolidAt {
                            p,
                            lo: LO,
                            span: SPAN,
                            n,
                            mark: false,
                        }),
                    };
                    let _ = g;
                    sample_node_at(&node, &s)
                };
                let (mut points, mut values) = (Vec::new(), Vec::new());
                while points.len() < 24 {
                    let g = [rand(), rand(), rand()];
                    let p = [0, 1, 2].map(|k| f64::from((LO[k] + g[k] * SPAN[k]) as f32));
                    // the normalized position, from the float32 one
                    let g = [0, 1, 2].map(|k| f64::from(((p[k] - LO[k]) / SPAN[k]) as f32));
                    let uv = [3.0 * rand() - 1.0, 3.0 * rand() - 1.0].map(|v| f64::from(v as f32));
                    // a face across each axis in turn, up and down, and a face across none
                    let mut n = [0.0; 3];
                    match points.len() % 8 {
                        i @ 0..6 => n[i / 2] = if i % 2 == 0 { 1.0 } else { -1.0 },
                        _ => n = [0.6, 0.0, -0.8],
                    }
                    let n = n.map(|c| f64::from(c as f32));
                    let v = value(g, p, uv, n);
                    let e = 2e-6;
                    let flat = [-e, e].into_iter().all(|d| {
                        let near = value(g, p.map(|x| x + d), uv.map(|x| x + d), n);
                        (0..3).all(|k| (near[k] - v[k]).abs() < 1e-3)
                    });
                    if flat {
                        points.push(json!([p, g, uv, n]));
                        values.push(json!(v.map(|x| x as f32)));
                    }
                }
                json!({
                    "name": name, "glsl": low.glsl, "constants": low.constants,
                    "inputs": low.inputs, "points": points, "values": values,
                })
            })
            .collect();
        json!({
            "note": "Written by `cargo test -p aitna-core shader` with REGOLD=1. \
                     Read by ide/test/browser/shader-kernels.test.mjs.",
            "cases": cases,
        })
    }

    #[test]
    fn the_fixture_holds_the_values_of_the_bake_kernels() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../ide/test/shader/kernels.json"
        );
        let now = serde_json::to_string(&fixture()).unwrap() + "\n";
        if std::env::var_os("REGOLD").is_some() {
            std::fs::write(path, &now).unwrap();
        }
        let have = std::fs::read_to_string(path).unwrap_or_default();
        assert!(
            have == now,
            "{path} is out of date: a kernel, its GLSL twin or the writer changed. \
             Run with REGOLD=1, then run ide/test/browser/shader-kernels.test.mjs."
        );
    }

    /// The constants of `patterns.glsl` that a cell kernel fades to.
    #[test]
    fn the_glsl_means_are_the_means_of_the_kernels() {
        for (pattern, means) in [("voronoi", VORONOI_MEAN), ("dots", DOTS_MEAN)] {
            let (tile, solid): (f64, f64) = (means.0.parse().unwrap(), means.1.parse().unwrap());
            let def = leaf(
                pattern,
                json!({"pitch": 1.0, "colours": [[0, 0, 0], [1, 1, 1]]}),
            );
            let node = node_from_value(&def, None).unwrap();
            let TexNode::Leaf(spec) = &node else {
                unreachable!()
            };
            let n = 90;
            let step = |i: i32| 0.137 + f64::from(i) * 0.3333;
            let (mut flat, mut deep) = (0.0, 0.0);
            for i in 0..n * n {
                for j in 0..n {
                    flat += crate::texbake::sample(spec, step(i), step(j))[0];
                }
            }
            for i in 0..n {
                for j in 0..n {
                    for k in 0..n {
                        deep += crate::texbake::sample3(spec, [step(i), step(j), step(k)])[0];
                    }
                }
            }
            let (flat, deep) = (flat / f64::from(n * n * n), deep / f64::from(n * n * n));
            assert!(
                (flat - tile).abs() < 0.002 && (deep - solid).abs() < 0.002,
                "{pattern}: {flat} in 2-D, {deep} in 3-D"
            );
            for v in [tile, solid] {
                assert!(KERNELS.contains(&format!("{v:.4}")));
            }
        }
    }

    /// An edit to a number must not change the text, or each step of a slider
    /// compiles a shader.
    #[test]
    fn a_number_is_not_in_the_text() {
        let tree = |t: f64, pitch: f64, c: f64| {
            let n = leaf("noise", json!({"pitch": pitch}));
            let m = op("smoothstep", &[n, json!(t), json!(0.6)]);
            let v = op("mix", &[json!([c, 0.1, 0.1]), json!(0.5), m]);
            let node = node_from_value(&v, None).unwrap();
            lower(&[("base_colour", &node, Reading::Solid)]).unwrap()
        };
        let (a, b) = (tree(0.4, 0.05, 0.2), tree(0.5, 0.002, 0.9));
        assert_eq!(a.glsl, b.glsl);
        assert_ne!(a.constants, b.constants);
    }

    /// Two channels that read one mask evaluate it once.
    #[test]
    fn a_shared_mask_is_written_once() {
        let n = leaf("noise", json!({"pitch": 0.05}));
        let mask = op("smoothstep", &[n, json!(0.4), json!(0.6)]);
        let base = op("mix", &[json!([1, 0, 0]), json!([0, 1, 0]), mask.clone()]);
        let base = node_from_value(&base, None).unwrap();
        let rough = node_from_value(&op("mul", &[json!(0.5), mask]), None).unwrap();
        let low = lower(&[
            ("base_colour", &base, Reading::Solid),
            ("roughness", &rough, Reading::Solid),
        ])
        .unwrap();
        assert_eq!(low.glsl.matches("aitnaNoise(").count(), 1, "{}", low.glsl);
    }

    /// A factor 0 turns a leaf off, and the shader then does not evaluate it.
    #[test]
    fn a_leaf_with_the_factor_zero_costs_nothing() {
        let part = |k: f64, p: &str| op("mul", &[json!(k), leaf(p, json!({"pitch": 0.05}))]);
        let sum = op("add", &[part(0.0, "voronoi"), part(1.0, "wave")]);
        let node = node_from_value(&sum, None).unwrap();
        let low = lower(&[("base_colour", &node, Reading::Solid)]).unwrap();
        assert!(!low.glsl.contains("aitnaVoronoi(") && low.glsl.contains("aitnaWave("));
    }

    /// What has no shader form is `None`, so the caller bakes it.
    #[test]
    fn an_image_and_the_marker_have_no_shader_form() {
        let marker = TexNode::Leaf(crate::texbake::missing_marker());
        assert_eq!(lower(&[("base_colour", &marker, Reading::Solid)]), None);
        let flat = TexNode::Const([0.5; 3]);
        assert_eq!(lower(&[("base_colour", &flat, Reading::Solid)]), None);
        let fine = node_from_value(&leaf("wave", json!({"pitch": 0.001})), None).unwrap();
        assert!(fits(&fine, [0.0; 3], [2.0; 3]));
        assert!(!fits(&fine, [0.0; 3], [1300.0, 1.0, 1.0]));
    }
}
