//! The flush decal: the footprints of its marks, and the raster that a GLB shows
//! (op-sem §3.9).
//!
//! A decal is a function of ONE 2-D coordinate, the DEVELOPMENT of the host face: a flat face
//! is its own development, and the wall of a cylinder unrolls to arc length and height. Each
//! mark lies in that plane with its own centre, turn and outline, and its mask is the sign of
//! the distance to the outline. So the raster and the UV of a corner read the same plane, a
//! layout of marks is one raster, and two triangles are enough for a face with many marks.
//!
//! `render.py::build_decal_material` COPIES the host material and splices a Mix Shader in front
//! of its output, so a second decal on the same faces mixes over the first. glTF has no shader
//! graph, so [`Stack`] bakes all layers of a slot to one raster, bottom first.

use crate::chart::{Globe, Sticker};
use crate::mat4::{Mat4, Vec3};
use crate::outline2::{distance, Loops};
use crate::mesh::Mesh;
use crate::relief::P2;
use crate::texbake::{
    linear8, normal_rgb, slope_of, srgb, Decode, Image, SolidAt, AUTO_MAX_PX, FINE_MAX_ROWS,
};
use serde_json::Value;
use std::f64::consts::{PI, TAU};
use std::rc::Rc;

mod carry;
pub mod layer;

/// How much bigger than its marks the raster is. The margin carries the HOST material out to
/// the border of the image, and the sampler clamps to that border, so each face outside the
/// marks shows the host.
pub const MARGIN: f64 = 1.25;

/// The fewest texels across the smallest mark. A raster of [`AUTO_MAX_PX`] that holds less
/// gives way to a larger one.
const MARK_PX: f64 = 48.0;

/// The part of a turn that a raster of a whole wall repeats at each end. No facet of a wall is
/// wider, so a triangle that crosses the seam stays in the raster.
const SEAM: f64 = PI / 8.0;

/// The UV of a corner that no raster covers. The sampler clamps it to the border.
const OFF: [f64; 2] = [1.0e4, 1.0e4];

/// A flush decal: the marks it paints inside, and the material.
#[derive(Clone, Debug, PartialEq)]
pub struct Decal {
    /// The decal material's own base colour.
    pub color: [f64; 3],
    /// The decal material's own base-colour texture, when it has one.
    pub tex: Option<Value>,
    /// The whole `MaterialDef`: a decal covers each channel of its host.
    pub mat: Value,
    /// The name of the `surface` that the finish names, when it names one.
    pub name: Option<String>,
    /// The identity of the decal material (`finish::mat_identity`).
    pub mid: String,
    /// How much of the host it covers.
    pub alpha: f64,
    marks: Vec<Mark>,
    /// The axis of the wall that holds the marks. A flat face has none.
    axis: Option<Vec3>,
    /// The part below, when a pattern of the material states a `frame:`.
    pub part: Option<Below>,
}

/// The texture space of the part below a mark: a pattern with a `frame:` reads it, so that it
/// meets the same pattern in the paint of the part.
#[derive(Clone, Debug, PartialEq)]
pub struct Below {
    map: Mat4,
    lo: Vec3,
    span: Vec3,
}

impl Below {
    /// The texture space of the triangle `t` of `m`, in the box of the whole part.
    pub fn new(m: &Mesh, t: usize) -> Below {
        let own = m.texture_space();
        let pos = own.as_ref().map_or(&m.pos, |s| &s.0);
        let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
        for p in pos {
            for k in 0..3 {
                (lo[k], hi[k]) = (lo[k].min(p[k]), hi[k].max(p[k]));
            }
        }
        Below { map: m.tex_of(t), lo, span: sub(hi, lo) }
    }

    /// The sample at the point `p` of the host, with the normal `n`.
    pub fn sample(&self, (p, n): (Vec3, Vec3)) -> SolidAt {
        // two tangents go through the map, so that the normal is right below a scale too
        let u = if n[0].abs() < 0.9 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] };
        let u = unit(cross(n, u)).unwrap_or([1.0, 0.0, 0.0]);
        let v = cross(n, u);
        let o = self.map.xform_point(p);
        let to = |d: Vec3| sub(self.map.xform_point([0, 1, 2].map(|k| p[k] + d[k])), o);
        let turn = if self.map.linear_det() < 0.0 { -1.0 } else { 1.0 };
        let n = unit(cross(to(u), to(v))).unwrap_or([0.0; 3]).map(|c| turn * c);
        SolidAt { p: o, lo: self.lo, span: self.span, n, mark: true }
    }
}

/// One mark as the wire gives it: a frame on the host, half extents and an outline.
#[derive(Clone, Debug, PartialEq)]
struct Mark {
    o: Vec3,
    n: Vec3,
    tu: Vec3,
    tv: Vec3,
    hw: f64,
    hh: f64,
    disc: bool,
    loops: Option<Rc<Loops>>,
    /// The axis of the wall is at `o − n·radius`.
    radius: f64,
    /// The chart of a mark on a cone or a sphere, and its place there: `[x, y, θ]`.
    sticker: Option<(Sticker, [f64; 3])>,
    /// The mesh of a swept tube below the mark.
    cells: Option<Rc<Cells>>,
}

/// The part of the mesh of a swept tube below a mark (`Tube::cells`, `chart.py::_tube_sticker`):
/// `s` metres along the rail and `w` metres round the section.
#[derive(Clone, Debug, PartialEq)]
struct Cells {
    s: Vec<f64>,
    w: Vec<f64>,
    /// For each node, `w` first: the point, and the `(x, y)` in the plane of the sticker.
    at: Vec<Vec3>,
    xy: Vec<P2>,
    /// The length of a whole turn, along the rail (0 when it does not close) and round.
    turn: P2,
    /// The footprint itself: `s` from and to, `w` from and to.
    reach: [f64; 4],
    /// The place and the turn of the footprint in the plane of the sticker.
    place: [f64; 3],
    /// How flat facets divide each cell ([`crate::net::Wall`]). 0 where a cell is smooth.
    diagonal: i64,
}

impl Cells {
    fn read(v: &Value) -> Option<Cells> {
        let nums = |k: &str| -> Option<Vec<f64>> {
            v.get(k)?.as_array()?.iter().map(Value::as_f64).collect()
        };
        let list = |k: &str| v.get(k).and_then(Value::as_array).into_iter().flatten();
        let turn = nums("turn")?;
        let c = Cells {
            s: nums("s")?,
            w: nums("w")?,
            at: list("at").map(crate::texbake::vec3).collect::<Option<_>>()?,
            xy: list("xy").map(|p| Some((p.get(0)?.as_f64()?, p.get(1)?.as_f64()?))).collect::<Option<_>>()?,
            turn: (*turn.first()?, *turn.get(1)?),
            reach: nums("box")?.try_into().ok()?,
            place: nums("place")?.try_into().ok()?,
            diagonal: v.get("diagonal").and_then(Value::as_i64).unwrap_or(0),
        };
        let n = c.s.len() * c.w.len();
        (c.s.len() > 1 && c.w.len() > 1 && c.at.len() == n && c.xy.len() == n).then_some(c)
    }

    /// The place `(s, w)` of a point of the mesh. `None` for a point off these cells.
    fn find(&self, p: Vec3) -> Option<P2> {
        let nw = self.w.len();
        let size = (self.turn.1 * 1e-3).powi(2);
        let mut best: Option<(f64, P2)> = None;
        fn see(best: &mut Option<(f64, P2)>, d: f64, at: P2) {
            if best.is_none_or(|b| d < b.0) {
                *best = Some((d, at));
            }
        }
        for (i, &s) in self.s.iter().enumerate() {
            for (j, &w) in self.w.iter().enumerate() {
                let d = sub(self.at[i * nw + j], p);
                see(&mut best, dot(d, d), (s, w));
            }
        }
        if best.is_some_and(|b| b.0 < size * 1e-6) {
            return best.map(|b| b.1);
        }
        // a vertex that a boolean made, inside a facet
        for i in 0..self.s.len() - 1 {
            for j in 0..nw - 1 {
                let k = [i * nw + j, (i + 1) * nw + j, (i + 1) * nw + j + 1, i * nw + j + 1];
                let q = [(self.s[i], self.w[j]), (self.s[i + 1], self.w[j]), (self.s[i + 1], self.w[j + 1]), (self.s[i], self.w[j + 1])];
                for t in if self.diagonal == -1 { [[0, 1, 3], [1, 2, 3]] } else { [[0, 1, 2], [0, 2, 3]] } {
                    let [a, b, c] = t.map(|n| self.at[k[n]]);
                    let (ab, ac, ap) = (sub(b, a), sub(c, a), sub(p, a));
                    let (d00, d01, d11) = (dot(ab, ab), dot(ab, ac), dot(ac, ac));
                    let (d20, d21) = (dot(ap, ab), dot(ap, ac));
                    let den = d00 * d11 - d01 * d01;
                    if den <= 0.0 {
                        continue;
                    }
                    let u = ((d11 * d20 - d01 * d21) / den).clamp(0.0, 1.0);
                    let v = ((d00 * d21 - d01 * d20) / den).clamp(0.0, 1.0 - u);
                    let near: Vec3 = std::array::from_fn(|n| a[n] + ab[n] * u + ac[n] * v);
                    let d = sub(near, p);
                    let to = |f: fn(P2) -> f64| {
                        let [a, b, c] = t.map(|n| f(q[n]));
                        a + (b - a) * u + (c - a) * v
                    };
                    see(&mut best, dot(d, d), (to(|q| q.0), to(|q| q.1)));
                }
            }
        }
        best.filter(|b| b.0 < size).map(|b| b.1)
    }

    /// `(s, w)` in the turn of the rail and of the section that these cells count in.
    fn near(&self, s: f64, w: f64) -> P2 {
        let near = |x: f64, to: f64, turn: f64| {
            if turn > 0.0 { x - turn * ((x - to) / turn).round() } else { x }
        };
        let [s0, s1, w0, w1] = self.reach;
        (near(s, 0.5 * (s0 + s1), self.turn.0), near(w, 0.5 * (w0 + w1), self.turn.1))
    }

    /// The cell that holds `(s, w)`: its four nodes, the two at the lower `s` first, and the place
    /// in it. `None` off these cells.
    fn cell(&self, s: f64, w: f64) -> Option<([usize; 4], P2)> {
        let (nw, e) = (self.w.len(), 1e-9 * self.turn.1);
        let cell = |l: &[f64], x: f64| {
            let k = l.partition_point(|&a| a <= x).clamp(1, l.len() - 1) - 1;
            let t = (x - l[k]) / (l[k + 1] - l[k]).max(1e-300);
            (x > l[0] - e && x < l[l.len() - 1] + e).then_some((k, t))
        };
        let ((i, a), (j, b)) = (cell(&self.s, s)?, cell(&self.w, w)?);
        let k = i * nw + j;
        Some(([k, k + 1, k + nw, k + nw + 1], (a, b)))
    }

    /// The footprint coordinate of `(s, w)`, in metres. Off these cells it is far away.
    fn local(&self, s: f64, w: f64) -> P2 {
        let Some((k, (a, b))) = self.cell(s, w) else { return (1e9, 1e9) };
        let mix = |f: fn(P2) -> f64| {
            let [p00, p01, p10, p11] = k.map(|k| f(self.xy[k]));
            match self.diagonal {
                1 if a >= b => return p00 + (p10 - p00) * a + (p11 - p10) * b,
                1 => return p00 + (p01 - p00) * b + (p11 - p01) * a,
                -1 if a + b <= 1.0 => return p00 + (p10 - p00) * a + (p01 - p00) * b,
                -1 => return p11 + (p01 - p11) * (1.0 - a) + (p10 - p11) * (1.0 - b),
                _ => {}
            }
            let lo = f(self.xy[k[0]]) * (1.0 - b) + f(self.xy[k[1]]) * b;
            let hi = f(self.xy[k[2]]) * (1.0 - b) + f(self.xy[k[3]]) * b;
            lo * (1.0 - a) + hi * a
        };
        let [x0, y0, th] = self.place;
        let (x, y, cs, sn) = (mix(|p| p.0) - x0, mix(|p| p.1) - y0, th.cos(), th.sin());
        (x * cs + y * sn, y * cs - x * sn)
    }

    /// The point of the mesh at `(s, w)`, and the normal of its facet.
    fn place(&self, (s, w): P2) -> Option<(Vec3, Vec3)> {
        let (k, (a, b)) = self.cell(s, w)?;
        let p = k.map(|k| self.at[k]);
        let mix = |u: Vec3, v: Vec3, t: f64| [0, 1, 2].map(|i| u[i] * (1.0 - t) + v[i] * t);
        let at = mix(mix(p[0], p[1], b), mix(p[2], p[3], b), a);
        // `x̂`, `ŷ` and the normal are right-handed, so the turn of `(x, y)` gives the side
        let n = cross(sub(p[3], p[0]), sub(p[1], p[2]));
        let d = |i: usize, j: usize| {
            let (u, v) = (self.xy[k[i]], self.xy[k[j]]);
            (v.0 - u.0, v.1 - u.1)
        };
        let (u, v) = (d(0, 3), d(2, 1));
        let side = if u.0 * v.1 - u.1 * v.0 < 0.0 { -1.0 } else { 1.0 };
        Some((at, unit(n)?.map(|c| c * side)))
    }
}

fn dot(a: Vec3, b: Vec3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn sub(a: Vec3, b: Vec3) -> Vec3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn cross(a: Vec3, b: Vec3) -> Vec3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
fn unit(a: Vec3) -> Option<Vec3> {
    let l = dot(a, a).sqrt();
    (l > 1e-9).then(|| a.map(|c| c / l))
}

impl Mark {
    /// The corners of a triangle on a cone or a sphere, in parts of the half extents of the mark.
    /// `None` for a triangle at the far side of the plane of the sticker, where the plane has its
    /// rim.
    fn on_sticker(&self, p: [Vec3; 3]) -> Option<[P2; 3]> {
        let (st, [x0, y0, turn]) = self.sticker.as_ref()?;
        let mid: Vec3 = std::array::from_fn(|i| (p[0][i] + p[1][i] + p[2][i]) / 3.0);
        let q = match st.angle(mid) {
            // on a cone the corners stay on one side of the cut
            Some(t0) => p.map(|c| {
                let th = st.angle(c).unwrap_or(t0);
                st.locate_at(c, th - TAU * ((th - t0) / TAU).round())
            }),
            None => p.map(|c| st.locate(c)),
        };
        let far = (0..3).any(|i| {
            let j = (i + 1) % 3;
            let d = sub(p[i], p[j]);
            (q[i].0 - q[j].0).hypot(q[i].1 - q[j].1) > 2.0 * dot(d, d).sqrt()
        });
        let (cs, sn) = (turn.cos(), turn.sin());
        let (hw, hh) = (self.hw.max(1e-12), self.hh.max(1e-12));
        (!far).then(|| {
            q.map(|(x, y)| {
                let (x, y) = (x - x0, y - y0);
                ((x * cs + y * sn) / hw, (y * cs - x * sn) / hh)
            })
        })
    }
}

impl Decal {
    /// The decal of a finish region: `rec` is its `decal` record, `mdef` its material.
    pub fn read(rec: &Value, mdef: &Value) -> Option<Decal> {
        let v3 = |v: Option<&Value>| v.and_then(crate::texbake::vec3);
        let mut marks: Vec<Mark> = Vec::new();
        for m in rec.get("marks")?.as_array()? {
            let num = |k: &str| m.get(k).and_then(Value::as_f64);
            let loops = m.get("loops").map(|l| {
                let read: Loops = l
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|c| {
                        let at = |p: &Value| Some((p.get(0)?.as_f64()?, p.get(1)?.as_f64()?));
                        c.as_array().into_iter().flatten().filter_map(at).collect()
                    })
                    .collect();
                // the marks of a layout share one outline
                match marks.last().and_then(|p| p.loops.clone()).filter(|p| **p == read) {
                    Some(same) => same,
                    None => Rc::new(read),
                }
            });
            marks.push(Mark {
                o: v3(m.get("o"))?,
                n: v3(m.get("n"))?,
                tu: v3(m.get("tu"))?,
                tv: v3(m.get("tv"))?,
                hw: num("hw")?,
                hh: num("hh")?,
                disc: m.get("kind").and_then(Value::as_str) == Some("disc"),
                loops,
                radius: num("radius").unwrap_or(0.0),
                sticker: match m.get("sticker") {
                    Some(s) => Some((Sticker::read(s)?, v3(s.get("at"))?)),
                    None => None,
                },
                cells: match m.get("cells") {
                    Some(c) => Some(Rc::new(Cells::read(c)?)),
                    None => None,
                },
            });
        }
        let axis = v3(rec.get("axis")).and_then(unit);
        if marks.is_empty() || axis.is_some() && marks.iter().any(|m| m.radius == 0.0 && m.sticker.is_none() && m.cells.is_none()) {
            return None;
        }
        let bc = mdef.get("base_colour");
        Some(Decal {
            color: v3(bc).unwrap_or([0.8, 0.8, 0.8]),
            tex: bc.filter(|v| crate::texbake::is_texture(v)).cloned(),
            mat: mdef.clone(),
            name: rec.get(crate::ir::MARK_NAME).and_then(Value::as_str).map(str::to_string),
            mid: crate::ir::mat_identity(mdef),
            alpha: alpha_of(mdef),
            marks,
            axis,
            part: None,
        })
    }

    /// This decal with the material `mdef`, whose numbers are other ones ([`crate::link`]).
    pub fn with_material(&self, mdef: &Value) -> Decal {
        // as in the finish pass: an unstated channel has its default
        let mdef = &crate::geo::complete_json(mdef);
        let bc = mdef.get("base_colour");
        Decal {
            color: bc.and_then(crate::texbake::vec3).unwrap_or([0.8, 0.8, 0.8]),
            tex: bc.filter(|v| crate::texbake::is_texture(v)).cloned(),
            alpha: alpha_of(mdef),
            mat: mdef.clone(),
            ..self.clone()
        }
    }

    /// Does a mark of this decal lie on one of the triangles `tris` of `m`? The box of the mark
    /// answers for its outline (`render.py::_marks_touch`).
    pub fn touches(&self, m: &Mesh, tris: &[usize]) -> bool {
        if self.marks[0].cells.is_some() {
            return !tris.is_empty(); // the selector gave the triangles below the marks
        }
        if self.marks[0].sticker.is_some() {
            return tris.iter().any(|&t| {
                let p = m.tris[t].map(|v| m.pos[v as usize]);
                self.marks.iter().any(|k| k.on_sticker(p).is_some_and(on_unit_square))
            });
        }
        let host = Host::of(std::slice::from_ref(self));
        let turn = host.turn();
        let facing = self.axis.is_none().then_some(self.marks[0].n);
        let faces: Vec<[P2; 3]> = tris
            .iter()
            .map(|&t| m.tris[t].map(|v| m.pos[v as usize]))
            .filter(|p| {
                let n = cross(sub(p[1], p[0]), sub(p[2], p[0]));
                facing.is_none_or(|f| dot(n, f) > 0.0)
            })
            .map(|p| p.map(|p| host.at(p)))
            .collect();
        self.marks.iter().any(|k| {
            let (c, ax, ay) = (host.at(k.o), host.along(k.o, k.tu), host.along(k.o, k.tv));
            let (hw, hh) = (k.hw.max(1e-12), k.hh.max(1e-12));
            faces.iter().any(|q| {
                // the corners stay together when the triangle crosses the seam of the wall
                let near = |s: f64, to: f64| {
                    if turn > 0.0 { s - turn * ((s - to) / turn).round() } else { s }
                };
                let first = near(q[0].0, c.0);
                on_unit_square(q.map(|(s, t)| {
                    let (ds, dt) = (near(s, first) - c.0, t - c.1);
                    ((ds * ax.0 + dt * ax.1) / hw, (ds * ay.0 + dt * ay.1) / hh)
                }))
            })
        })
    }

    /// Is this decal one mark that paints the same points as the flat mesh `m`, which has the
    /// area `area` on one side? The mesh lies in the mark and the two areas are equal. The
    /// tolerance lets a round edge have other facets.
    pub fn covers(&self, m: &Mesh, area: f64) -> bool {
        let [k] = &self.marks[..] else { return false };
        let slack = 5e-3 * k.hw.max(k.hh);
        let own = match &k.loops {
            _ if k.disc => PI * k.hw * k.hw,
            Some(loops) => {
                // a hole turns against its outline
                let twice = |c: &Vec<P2>| -> f64 {
                    c.iter().zip(c.iter().cycle().skip(1)).map(|(a, b)| a.0 * b.1 - b.0 * a.1).sum()
                };
                (loops.iter().map(twice).sum::<f64>() / 2.0).abs()
            }
            None => 4.0 * k.hw * k.hh,
        };
        let holds = |p: Vec3| {
            let d = sub(p, k.o);
            let (x, y) = (dot(d, k.tu), dot(d, k.tv));
            let depth = match &k.loops {
                _ if k.disc => k.hw - x.hypot(y),
                Some(loops) => distance(loops, x, y),
                None => (k.hw - x.abs()).min(k.hh - y.abs()),
            };
            depth > -slack && dot(d, k.n).abs() < slack
        };
        let centre = |t: &[u32; 3]| [0, 1, 2].map(|i| t.iter().map(|&v| m.pos[v as usize][i]).sum::<f64>() / 3.0);
        (own - area).abs() < 0.01 * area && m.pos.iter().all(|&p| holds(p)) && m.tris.iter().all(|t| holds(centre(t)))
    }

    /// Does a pattern of the material state a `frame:`?
    pub fn is_framed(&self) -> bool {
        let of = |k: &str| self.mat.get(k).is_some_and(crate::texbake::is_framed);
        ["base_colour", "metallic", "roughness", "emission", "normal", "alpha"].into_iter().any(of)
    }
}

/// The `alpha:` of a material. A texture has its own paint, and 1 here.
fn alpha_of(mdef: &Value) -> f64 {
    mdef.get("alpha").and_then(Value::as_f64).map_or(1.0, |a| a.clamp(0.0, 1.0))
}

/// Do the triangle `q` and the square from -1 to 1 share an area? They do not when a side of one
/// of the two separates them.
fn on_unit_square(q: [P2; 3]) -> bool {
    let side = |k: usize| (q[k].1 - q[(k + 1) % 3].1, q[(k + 1) % 3].0 - q[k].0);
    [(1.0, 0.0), (0.0, 1.0), side(0), side(1), side(2)].iter().all(|n: &P2| {
        let at = q.map(|p| n.0 * p.0 + n.1 * p.1);
        let far = n.0.abs() + n.1.abs();
        let (lo, hi) = (at[0].min(at[1]).min(at[2]), at[0].max(at[1]).max(at[2]));
        lo < far * (1.0 - 1e-9) && hi > -far * (1.0 - 1e-9)
    })
}

impl Decal {
    /// The triangles of a swept tube below its marks. `None` for another host, whose selector
    /// gives them.
    pub fn triangles(&self, m: &Mesh) -> Option<Vec<usize>> {
        let cells: Vec<&Cells> = self.marks.iter().filter_map(|m| m.cells.as_deref()).collect();
        if cells.is_empty() {
            return None;
        }
        let on = |c: &Cells, t: &[u32; 3]| {
            let p = t.map(|v| m.pos[v as usize]);
            // the middle too: the corners of an end cap are on the wall
            let mid: Vec3 = std::array::from_fn(|i| (p[0][i] + p[1][i] + p[2][i]) / 3.0);
            [p[0], p[1], p[2], mid].into_iter().all(|q| c.find(q).is_some())
        };
        let below = |t: &[u32; 3]| cells.iter().any(|c| on(c, t));
        Some((0..m.tris.len()).filter(|&i| below(&m.tris[i])).collect())
    }
}

/// The development of the host: the plane that all marks of a slot lie in.
enum Host {
    /// Origin and tangents.
    Flat(Vec3, Vec3, Vec3),
    /// A point of the axis at height 0, the axis, the direction of angle 0, the one a quarter
    /// turn on, the radius.
    Wall(Vec3, Vec3, Vec3, Vec3, f64),
    /// The plane of one mark on a sphere, or of a cone. The cone unrolls to it, so each facet
    /// and each of many marks has its true size there.
    Sticker(Sticker),
    /// A sphere with many marks.
    Globe(Globe),
    /// A swept tube: the metres round the section, and along the rail. The rail starts at the
    /// last number, which is in the largest gap between two marks when the rail closes.
    Tube(Vec<Rc<Cells>>, f64),
}

impl Host {
    fn of(decals: &[Decal]) -> Host {
        let d = &decals[0];
        let m = &d.marks[0];
        if m.cells.is_some() {
            let cells: Vec<Rc<Cells>> =
                decals.iter().flat_map(|d| &d.marks).filter_map(|m| m.cells.clone()).collect();
            let turn = cells[0].turn.0;
            let mid = |c: &Rc<Cells>| {
                let s = 0.5 * (c.reach[0] + c.reach[1]);
                if turn > 0.0 { s - turn * (s / turn).floor() } else { s }
            };
            let mut at: Vec<f64> = cells.iter().map(mid).collect();
            at.sort_by(f64::total_cmp);
            let next = |i: usize| at.get(i + 1).copied().unwrap_or(at[0] + turn);
            let gap = |i: &usize| next(*i) - at[*i];
            let widest = (0..at.len()).max_by(|a, b| gap(a).total_cmp(&gap(b)).then(b.cmp(a)));
            let from = widest.map_or(0.0, |i| 0.5 * (at[i] + next(i)));
            return Host::Tube(cells, if turn > 0.0 { from } else { 0.0 });
        }
        if let Some((st, _)) = &m.sticker {
            let mut all = decals.iter().flat_map(|d| &d.marks);
            if all.all(|q| q.sticker.as_ref().is_some_and(|(s, _)| s.same_anchor(st))) {
                return Host::Sticker(st.clone());
            }
            if let Some(g) = st.globe(d.axis.unwrap_or(m.tv)) {
                return Host::Globe(g);
            }
            // the cut of the cone goes to the middle of the largest gap between two marks
            let marks = decals.iter().flat_map(|d| &d.marks);
            let mut around: Vec<f64> = marks.filter_map(|q| st.angle(q.o)).collect();
            around.sort_by(f64::total_cmp);
            let next = |i: usize| around.get(i + 1).copied().unwrap_or(around[0] + TAU);
            let gap = |i: &usize| next(*i) - around[*i];
            let widest = (0..around.len()).max_by(|a, b| gap(a).total_cmp(&gap(b)).then(b.cmp(a)));
            let cut = widest.map_or(PI, |i| 0.5 * (around[i] + next(i)));
            return Host::Sticker(st.turned(cut - PI));
        }
        let Some(a) = d.axis else { return Host::Flat(m.o, m.tu, m.tv) };
        let c = sub(m.o, m.n.map(|k| k * m.radius));
        let e1 = unit(sub(m.o, c)).unwrap_or(m.n);
        Host::Wall(c, a, e1, cross(a, e1), m.radius.abs())
    }

    /// The plane coordinate of a point of the host. On a wall `s` is in half a turn of 0.
    fn at(&self, p: Vec3) -> P2 {
        match *self {
            Host::Sticker(ref st) => st.locate(p),
            Host::Globe(ref u) => u.at(p),
            // a corner that no mark needs has no place
            Host::Tube(ref all, from) => all
                .iter()
                .find_map(|c| c.find(p))
                .map_or((f64::NAN, f64::NAN), |(s, w)| (w, rail(s, all[0].turn.0, from))),
            Host::Flat(o, tu, tv) => (dot(sub(p, o), tu), dot(sub(p, o), tv)),
            Host::Wall(c, a, e1, e2, r) => {
                let w = sub(p, c);
                (r * libm::atan2(dot(w, e2), dot(w, e1)), dot(w, a))
            }
        }
    }

    /// A tangent direction at the point `p` of the host, in the plane.
    fn along(&self, p: Vec3, d: Vec3) -> P2 {
        match *self {
            // the marks of a tube give their own (`Stack::new`)
            Host::Tube(..) => (0.0, 1.0),
            Host::Sticker(_) | Host::Globe(_) => {
                const E: f64 = 1e-6;
                let to = |k: f64| self.at(std::array::from_fn(|i| p[i] + k * E * d[i]));
                let (a, b) = (to(-1.0), to(1.0));
                let (x, y) = (b.0 - a.0, b.1 - a.1);
                let l = (x * x + y * y).sqrt().max(1e-300);
                (x / l, y / l)
            }
            Host::Flat(_, tu, tv) => (dot(d, tu), dot(d, tv)),
            Host::Wall(c, a, e1, _, _) => {
                let w = sub(p, c);
                let h = dot(w, a);
                let out = unit(sub(w, a.map(|k| k * h))).unwrap_or(e1);
                (dot(d, cross(a, out)), dot(d, a))
            }
        }
    }

    /// The point of the host at the plane coordinate `(s, t)`, and its normal: the inverse of
    /// [`Host::at`].
    fn point(&self, (s, t): P2) -> (Vec3, Vec3) {
        let sum = |o: Vec3, a: f64, d: Vec3, b: f64, e: Vec3| {
            [0, 1, 2].map(|k| o[k] + a * d[k] + b * e[k])
        };
        match *self {
            Host::Flat(o, tu, tv) => (sum(o, s, tu, t, tv), cross(tu, tv)),
            Host::Wall(c, a, e1, e2, r) => {
                let th = s / r;
                let n = sum([0.0; 3], libm::cos(th), e1, libm::sin(th), e2);
                (sum(c, r, n, t, a), n)
            }
            Host::Sticker(ref st) => {
                let (p, n, ..) = st.sample(s, t);
                (p, n)
            }
            Host::Globe(ref g) => g.point(s, t),
            // the plane of a tube is `(w, s)`
            Host::Tube(ref all, _) => {
                let place = |c: &Rc<Cells>| c.place(c.near(t, s));
                all.iter().find_map(place).unwrap_or(([0.0; 3], [0.0, 0.0, 1.0]))
            }
        }
    }

    /// The length of a whole turn, or 0 for a plane that does not close.
    fn turn(&self) -> f64 {
        match self {
            Host::Flat(..) | Host::Sticker(_) => 0.0,
            Host::Wall(_, _, _, _, r) => TAU * r,
            Host::Globe(u) => u.turn(),
            Host::Tube(all, _) => all[0].turn.1,
        }
    }

    /// The length of a whole turn along the other axis: that of a rail that closes, or 0.
    fn up(&self) -> f64 {
        match self {
            Host::Tube(all, _) => all[0].turn.0,
            _ => 0.0,
        }
    }

    /// The point of a cone or a sphere at a plane coordinate, which [`Spot::local`] reads. It
    /// needs none on the other hosts.
    fn on_sticker(&self, at: P2) -> Option<Vec3> {
        matches!(self, Host::Sticker(_) | Host::Globe(_)).then(|| self.point(at).0)
    }

    /// The box of a mark about its centre `c` in the plane, as `(ex, ey)`. A mark on a cone or
    /// a sphere has curved sides there, and one that holds a pole goes the whole way round.
    fn reach(&self, st: &Sticker, m: &Mark, at: [f64; 3], c: P2) -> P2 {
        let (cs, sn) = (at[2].cos(), at[2].sin());
        let turn = self.turn();
        let (mut ex, mut ey) = (0.0f64, 0.0f64);
        let mut see = |s: f64, t: f64| {
            let ds = s - c.0;
            let ds = if turn > 0.0 { ds - turn * (ds / turn).round() } else { ds };
            (ex, ey) = (ex.max(ds.abs()), ey.max((t - c.1).abs()));
        };
        for i in 0..64 {
            let k = f64::from(i % 16) / 8.0 - 1.0;
            let (x, y) = [(k, -1.0), (1.0, k), (-k, 1.0), (-1.0, -k)][i as usize / 16];
            let (x, y) = (x * m.hw, y * m.hh);
            let p = st.sample(at[0] + x * cs - y * sn, at[1] + x * sn + y * cs).0;
            let (s, t) = self.at(p);
            see(s, t);
        }
        if let Host::Globe(u) = self {
            for pole in u.poles() {
                let (x, y) = st.locate(pole);
                let (x, y) = (x - at[0], y - at[1]);
                if (x * cs + y * sn).abs() < m.hw && (y * cs - x * sn).abs() < m.hh {
                    see(c.0 + 0.5 * turn, self.at(pole).1);
                    see(c.0 - 0.499 * turn, self.at(pole).1);
                }
            }
        }
        (ex * 1.01, ey * 1.01)
    }
}

/// A sample of a mark, for the function that paints it.
pub struct Place<'a> {
    /// The footprint coordinate, in metres.
    pub at: P2,
    /// The same as a part of the half extents.
    pub part: P2,
    on: Ground<'a>,
}

/// What a sample of a mark lies on.
#[derive(Clone, Copy)]
enum Ground<'a> {
    /// A place in the plane of the host.
    Plane(&'a Host, P2),
    /// A mark that is a layer of its own ([`layer`]).
    Mark(&'a Host, &'a Spot),
}

impl Place<'_> {
    /// The point of the host below, and its normal.
    pub fn below(&self) -> (Vec3, Vec3) {
        match self.on {
            Ground::Plane(host, at) => host.point(at),
            Ground::Mark(host, spot) => spot.point(host, self.at),
        }
    }
}

/// One mark in the plane of the host.
struct Spot {
    c: P2,
    ax: P2,
    ay: P2,
    /// Half of its box along the axes of the plane.
    ex: f64,
    ey: f64,
    hw: f64,
    hh: f64,
    outline: Outline,
    sticker: Option<(Sticker, [f64; 3])>,
    cells: Option<Rc<Cells>>,
}

/// `s` on a rail that starts at `from`. A rail that does not close has no `turn`.
fn rail(s: f64, turn: f64, from: f64) -> f64 {
    if turn > 0.0 { s - turn * ((s - from) / turn).floor() } else { s }
}

enum Outline {
    Disc,
    Quad,
    Region(Rc<Field>),
}

impl Spot {
    /// The footprint coordinate of the plane point `(s, t)`: metres from the centre of the
    /// mark, along its own axes.
    fn local(&self, s: f64, t: f64, turn: f64, p: Option<Vec3>) -> P2 {
        if let Some(c) = &self.cells {
            let (s, w) = c.near(t, s); // the plane is `(w, s)`
            return c.local(s, w);
        }
        if let (Some((st, [x0, y0, th])), Some(p)) = (&self.sticker, p) {
            let (x, y) = st.locate(p);
            let (x, y, cs, sn) = (x - x0, y - y0, th.cos(), th.sin());
            return (x * cs + y * sn, y * cs - x * sn);
        }
        let (mut ds, dt) = (s - self.c.0, t - self.c.1);
        if turn > 0.0 {
            ds -= turn * (ds / turn).round();
        }
        (ds * self.ax.0 + dt * self.ax.1, ds * self.ay.0 + dt * self.ay.1)
    }

    /// The footprint coordinate of a point of the host. `None` for a point off the cells of a
    /// tube.
    fn at(&self, host: &Host, p: Vec3) -> Option<P2> {
        if let Some(c) = &self.cells {
            let (s, w) = c.find(p)?;
            let (s, w) = c.near(s, w);
            return Some(c.local(s, w));
        }
        let (s, t) = if self.sticker.is_some() { self.c } else { host.at(p) };
        Some(self.local(s, t, host.turn(), Some(p)))
    }

    /// The point of the host at the footprint coordinate `(x, y)`, and its normal: the inverse of
    /// [`Spot::local`].
    fn point(&self, host: &Host, (x, y): P2) -> (Vec3, Vec3) {
        if let Some((st, [x0, y0, th])) = &self.sticker {
            let (cs, sn) = (th.cos(), th.sin());
            let (p, n, ..) = st.sample(x0 + x * cs - y * sn, y0 + x * sn + y * cs);
            return (p, n);
        }
        let Some(c) = &self.cells else {
            let (ax, ay) = (self.ax, self.ay);
            return host.point((self.c.0 + x * ax.0 + y * ay.0, self.c.1 + x * ax.1 + y * ay.1));
        };
        // the cells have no inverse in closed form, so walk to the place from the middle
        let [s0, s1, w0, w1] = c.reach;
        let (mut s, mut w) = (0.5 * (s0 + s1), 0.5 * (w0 + w1));
        let inside = |v: f64, all: &[f64]| v.clamp(all[0], all[all.len() - 1]);
        let e = 1e-4 * c.turn.1;
        for _ in 0..8 {
            let at = c.local(s, w);
            let off = (x - at.0, y - at.1);
            // a step that leaves the cells goes the other way
            let es = if s + e > c.s[c.s.len() - 1] { -e } else { e };
            let ew = if w + e > c.w[c.w.len() - 1] { -e } else { e };
            let (a, b) = (c.local(s + es, w), c.local(s, w + ew));
            let (ds, dw) = (((a.0 - at.0) / es, (a.1 - at.1) / es), ((b.0 - at.0) / ew, (b.1 - at.1) / ew));
            let det = ds.0 * dw.1 - ds.1 * dw.0;
            if det.abs() < 1e-9 {
                break;
            }
            s = inside(s + (off.0 * dw.1 - off.1 * dw.0) / det, &c.s);
            w = inside(w + (ds.0 * off.1 - ds.1 * off.0) / det, &c.w);
        }
        c.place((s, w)).unwrap_or((self.middle(c), [0.0, 0.0, 1.0]))
    }

    fn middle(&self, c: &Cells) -> Vec3 {
        c.at[c.at.len() / 2]
    }

    /// The corners of a triangle of the host in the footprint coordinate, in metres, where the
    /// chart of the mark is its own. `None` for a triangle that the chart does not hold.
    fn corners(&self, mark: &Mark, p: [Vec3; 3]) -> Option<[P2; 3]> {
        let Some(c) = &self.cells else {
            return mark.on_sticker(p).map(|q| q.map(|(x, y)| (x * mark.hw.max(1e-12), y * mark.hh.max(1e-12))));
        };
        let [a, b, d] = p.map(|p| c.find(p));
        let at = [a?, b?, d?].map(|(s, w)| {
            let (s, w) = c.near(s, w);
            c.local(s, w)
        });
        at.iter().all(|q| q.0.abs() < 1e8).then_some(at)
    }

    /// The part of a sample of width `w` that the mark covers.
    fn cover(&self, x: f64, y: f64, w: f64) -> f64 {
        let d = match &self.outline {
            Outline::Disc => self.hw - (x * x + y * y).sqrt(),
            Outline::Quad => (self.hw - x.abs()).min(self.hh - y.abs()),
            Outline::Region(f) => f.at(x, y, w),
        };
        (0.5 + d / w).clamp(0.0, 1.0)
    }
}

/// The signed distance to an outline, with a grid that says where the outline is. Only a cell
/// near the outline reads its edges.
struct Field {
    loops: Rc<Loops>,
    lo: P2,
    cell: P2,
    /// How far from a cell its edges are kept.
    band: f64,
    cells: Vec<Cell>,
}

enum Cell {
    In,
    Out,
    Near(Vec<(P2, P2)>),
}

const GRID: usize = 48;

impl Field {
    fn new(loops: &Rc<Loops>, hw: f64, hh: f64) -> Field {
        let n = GRID as f64;
        let cell = ((2.0 * hw / n).max(1e-12), (2.0 * hh / n).max(1e-12));
        let band = 0.5 * cell.0.max(cell.1);
        let lo = (-hw, -hh);
        let mut near: Vec<Vec<(P2, P2)>> = vec![Vec::new(); GRID * GRID];
        for c in loops.iter() {
            for i in 0..c.len() {
                let (a, b) = (c[i], c[(i + 1) % c.len()]);
                let span = |p: f64, q: f64, lo: f64, k: f64| {
                    let at = |v: f64| (((v - lo) / k) as i64).clamp(0, GRID as i64 - 1) as usize;
                    at(p.min(q) - band)..=at(p.max(q) + band)
                };
                for j in span(a.1, b.1, lo.1, cell.1) {
                    for i in span(a.0, b.0, lo.0, cell.0) {
                        near[j * GRID + i].push((a, b));
                    }
                }
            }
        }
        let mid = |i: usize, lo: f64, k: f64| lo + (i as f64 + 0.5) * k;
        let cells = near
            .into_iter()
            .enumerate()
            .map(|(k, e)| {
                if !e.is_empty() {
                    return Cell::Near(e);
                }
                let (x, y) = (mid(k % GRID, lo.0, cell.0), mid(k / GRID, lo.1, cell.1));
                if distance(loops, x, y) > 0.0 { Cell::In } else { Cell::Out }
            })
            .collect();
        Field { loops: loops.clone(), lo, cell, band, cells }
    }

    /// [`distance`], exact where it is less than the band and with the right sign elsewhere.
    fn at(&self, x: f64, y: f64, w: f64) -> f64 {
        let (i, j) = ((x - self.lo.0) / self.cell.0, (y - self.lo.1) / self.cell.1);
        let n = GRID as f64;
        if w > self.band || i < 0.0 || j < 0.0 || i >= n || j >= n {
            return distance(&self.loops, x, y);
        }
        let edges = match &self.cells[j as usize * GRID + i as usize] {
            Cell::In => return self.band,
            Cell::Out => return -self.band,
            Cell::Near(e) => e,
        };
        let mut best = f64::INFINITY;
        for &((ax, ay), (bx, by)) in edges {
            let (dx, dy, px, py) = (bx - ax, by - ay, x - ax, y - ay);
            let l2 = dx * dx + dy * dy;
            let t = if l2 > 0.0 { ((px * dx + py * dy) / l2).clamp(0.0, 1.0) } else { 0.0 };
            let (ex, ey) = (px - dx * t, py - dy * t);
            best = best.min(ex * ex + ey * ey);
        }
        let mut odd = false;
        for c in self.loops.iter() {
            let Some(&(mut ax, mut ay)) = c.last() else { continue };
            for &(bx, by) in c {
                if (ay > y) != (by > y) && x < ax + (y - ay) / (by - ay) * (bx - ax) {
                    odd = !odd;
                }
                (ax, ay) = (bx, by);
            }
        }
        if odd { best.sqrt() } else { -best.sqrt() }
    }
}

/// All decals of one slot, bottom first, in the plane of their host.
pub struct Stack {
    host: Host,
    layers: Vec<Vec<Spot>>,
    lo: P2,
    hi: P2,
    facing: Option<Vec3>,
}

impl Stack {
    /// `decals` is not empty: a slot with no decal has no stack.
    pub fn new(decals: &[Decal]) -> Stack {
        let host = Host::of(decals);
        let mut fields: Vec<Rc<Field>> = Vec::new();
        let layers: Vec<Vec<Spot>> = decals
            .iter()
            .map(|d| {
                d.marks
                    .iter()
                    .map(|m| {
                        let (ax, ay) = (host.along(m.o, m.tu), host.along(m.o, m.tv));
                        let outline = match &m.loops {
                            None if m.disc => Outline::Disc,
                            None => Outline::Quad,
                            Some(l) => {
                                let known = fields.iter().find(|f| Rc::ptr_eq(&f.loops, l));
                                let f = known.cloned().unwrap_or_else(|| {
                                    fields.push(Rc::new(Field::new(l, m.hw, m.hh)));
                                    fields[fields.len() - 1].clone()
                                });
                                Outline::Region(f)
                            }
                        };
                        let (ex, ey) = if m.disc {
                            (m.hw, m.hw)
                        } else {
                            (
                                ax.0.abs() * m.hw + ay.0.abs() * m.hh,
                                ax.1.abs() * m.hw + ay.1.abs() * m.hh,
                            )
                        };
                        let (sticker, cells) = (m.sticker.clone(), m.cells.clone());
                        if let (Some(k), Host::Tube(_, from)) = (&cells, &host) {
                            let [s0, s1, w0, w1] = k.reach;
                            let (s, w) = (0.5 * (s0 + s1), 0.5 * (w0 + w1));
                            // how the footprint coordinate runs over the plane, at the middle
                            let e = 1e-4 * k.turn.1;
                            let d = |a: P2, b: P2| ((b.0 - a.0) / (2.0 * e), (b.1 - a.1) / (2.0 * e));
                            let round = d(k.local(s, w - e), k.local(s, w + e));
                            let along = d(k.local(s - e, w), k.local(s + e, w));
                            let (ax, ay) = ((round.0, along.0), (round.1, along.1));
                            let c = (w, rail(s, k.turn.0, *from));
                            let (ex, ey) = (0.505 * (w1 - w0), 0.505 * (s1 - s0));
                            return Spot { c, ax, ay, ex, ey, hw: m.hw, hh: m.hh, outline, sticker, cells };
                        }
                        let c = host.at(m.o);
                        let (ex, ey) = match &m.sticker {
                            Some((st, at)) => host.reach(st, m, *at, c),
                            None => (ex, ey),
                        };
                        Spot { c, ax, ay, ex, ey, hw: m.hw, hh: m.hh, outline, sticker, cells }
                    })
                    .collect()
            })
            .collect();
        let spots = || layers.iter().flatten();
        let (lo_t, hi_t) = spots().fold((f64::MAX, f64::MIN), |(lo, hi), s| {
            (lo.min(s.c.1 - s.ey * MARGIN), hi.max(s.c.1 + s.ey * MARGIN))
        });
        let mut wide: Vec<P2> =
            spots().map(|s| (s.c.0 - s.ex * MARGIN, s.c.0 + s.ex * MARGIN)).collect();
        wide.sort_by(|a, b| a.0.total_cmp(&b.0));
        let (lo_s, hi_s) = extent(&wide, host.turn());
        let facing = match host {
            Host::Flat(..) => Some(decals[0].marks[0].n),
            _ => None,
        };
        Stack { host, layers, lo: (lo_s, lo_t), hi: (hi_s, hi_t), facing }
    }

    /// The UV of a plane coordinate, `v` up.
    fn uv(&self, s: f64, t: f64) -> [f64; 2] {
        [
            (s - self.lo.0) / (self.hi.0 - self.lo.0).max(1e-12),
            (t - self.lo.1) / (self.hi.1 - self.lo.1).max(1e-12),
        ]
    }

    /// The UV of the three corners of each triangle in `tris`, `v` up. A triangle that turns
    /// away from the marks reads the border.
    pub fn corner_uv(&self, m: &Mesh, tris: &[usize]) -> Vec<[f64; 2]> {
        let mut uv = vec![OFF; m.tris.len() * 3];
        let turn = self.host.turn();
        let mid = 0.5 * (self.lo.0 + self.hi.0);
        let near = |s: f64, to: f64| if turn > 0.0 { s - turn * ((s - to) / turn).round() } else { s };
        for &t in tris {
            let p = m.tris[t].map(|v| m.pos[v as usize]);
            let n = cross(sub(p[1], p[0]), sub(p[2], p[0]));
            if self.facing.is_some_and(|f| dot(n, f) <= 0.0) {
                continue;
            }
            let q = p.map(|p| self.host.at(p));
            if q.iter().any(|q| q.0.is_nan()) {
                continue;
            }
            let up = self.host.up();
            let q = q.map(|c| {
                let t = if up > 0.0 { c.1 - up * ((c.1 - q[0].1) / up).round() } else { c.1 };
                (c.0, t)
            });
            if let Host::Sticker(st) = &self.host {
                // a facet that crosses the cut of a cone stays whole on one side of it
                let mid: Vec3 = std::array::from_fn(|i| (p[0][i] + p[1][i] + p[2][i]) / 3.0);
                if let Some(t0) = st.angle(mid) {
                    for (k, &c) in p.iter().enumerate() {
                        let th = st.angle(c).unwrap_or(t0);
                        let th = th - TAU * ((th - t0) / TAU).round();
                        let (s, t_) = st.locate_at(c, th);
                        uv[3 * t + k] = self.uv(s, t_);
                    }
                    continue;
                }
                // a triangle at the far point of a sphere, where the plane has its rim
                let far = |i: usize, j: usize| {
                    let (a, b) = (q[i], q[j]);
                    let d = sub(p[i], p[j]);
                    (a.0 - b.0).hypot(a.1 - b.1) > 2.0 * dot(d, d).sqrt()
                };
                if far(0, 1) || far(1, 2) || far(2, 0) {
                    continue;
                }
            }
            // a pole of a sphere has no angle of its own: it takes the one between its neighbours
            let mut q = q;
            if let Host::Globe(g) = &self.host {
                let pole = |k: usize| g.poles().iter().any(|c| {
                    let d = sub(p[k], *c);
                    dot(d, d).sqrt() < 1e-6 * g.turn()
                });
                if let Some(k) = (0..3).find(|&k| pole(k)) {
                    let (a, b) = (q[(k + 1) % 3].0, q[(k + 2) % 3].0);
                    q[k].0 = a + 0.5 * (near(b, a) - a);
                    // start from a corner that has an angle
                    let s = near(a, mid);
                    q = q.map(|c| (near(c.0, s), c.1));
                }
            }
            // the corners stay together when the triangle crosses the seam of the wall
            let first = near(q[0].0, mid);
            for (k, &(s, t_)) in q.iter().enumerate() {
                uv[3 * t + k] = self.uv(near(s, first), t_);
            }
        }
        uv
    }

    /// The size of the raster: `detail` for a slot with one mark, and as many texels for each
    /// of many marks up to [`AUTO_MAX_PX`]. A mark with less than [`MARK_PX`] texels asks for
    /// more.
    pub fn size(&self, detail: u32) -> (u32, u32) {
        let detail = f64::from(detail);
        let side = |len: f64, least: f64| {
            let marks = len / (2.0 * least).max(1e-12);
            let want = (marks * detail / MARGIN).min(f64::from(AUTO_MAX_PX).max(detail));
            let need = want.max(marks * MARK_PX).min(f64::from(FINE_MAX_ROWS)).max(detail);
            ((need - 1e-6).ceil() as u32).next_power_of_two()
        };
        let least = |f: fn(&Spot) -> f64| self.layers.iter().flatten().map(f).fold(f64::MAX, f64::min);
        (
            side(self.hi.0 - self.lo.0, least(|s| s.ex)),
            side(self.hi.1 - self.lo.1, least(|s| s.ey)),
        )
    }

    /// The composite of the layers over `host`, bottom first, in linear values.
    /// `paint(layer, place)` is the value of a layer at a sample, and how much it covers.
    pub fn bake(
        &self,
        (w, h): (u32, u32),
        host: [f64; 3],
        paint: impl Fn(usize, &Place) -> ([f64; 3], f64),
    ) -> Vec<[f64; 3]> {
        self.composite((w, h), host, |k, _, p| paint(k, p))
    }

    /// The layers without their host, for a host that is a field. `paint` is that of
    /// [`Stack::bake`].
    pub fn sheet(&self, (w, h): (u32, u32), paint: impl Fn(usize, &Place) -> ([f64; 3], f64)) -> Sheet {
        let black = self.bake((w, h), [0.0; 3], &paint);
        let white = self.bake((w, h), [1.0; 3], &paint);
        let texels = black.into_iter().zip(white).map(|(p, q)| (p, q[0] - p[0])).collect();
        Sheet { w: w as usize, h: h as usize, texels }
    }

    /// The texels for each metre that give the smallest mark `across` texels.
    pub fn density(&self, across: f64) -> f64 {
        let spots = self.layers.iter().flatten();
        let least = spots.map(|s| 2.0 * s.ex.min(s.ey)).fold(f64::MAX, f64::min);
        across / least.max(1e-6)
    }

    /// The normal texture of the layers, in the tangent frame of the raster. The host is flat,
    /// and `height(layer, place)` is the height of a layer at a sample, in units
    /// of [`BUMP_RELIEF_M`](crate::texbake::BUMP_RELIEF_M). `alpha` is how much it covers.
    pub fn bake_normal(
        &self,
        (w, h): (u32, u32),
        height: impl Fn(usize, &Place) -> f64,
        alpha: impl Fn(usize, &Place) -> f64,
    ) -> Image {
        let texel = ((self.hi.0 - self.lo.0) / f64::from(w)).max((self.hi.1 - self.lo.1) / f64::from(h));
        let e = 0.5 * texel;
        let px = self.composite((w, h), [0.0; 3], |k, spot, p| {
            let ((x, y), part) = (p.at, p.part);
            let slope = |a: f64, b: f64| slope_of((b - a) / (2.0 * e), 1.0);
            let (ex, ey) = (e / spot.hw.max(1e-12), e / spot.hh.max(1e-12));
            let at = |i: f64, j: f64| {
                let (u, v) = (spot.ax, spot.ay);
                let on = match p.on {
                    Ground::Plane(host, at) => {
                        Ground::Plane(host, (at.0 + e * (i * u.0 + j * v.0), at.1 + e * (i * u.1 + j * v.1)))
                    }
                    mark => mark,
                };
                height(k, &Place {
                    at: (x + i * e, y + j * e),
                    part: (part.0 + i * ex, part.1 + j * ey),
                    on,
                })
            };
            let (dx, dy) = (slope(at(-1.0, 0.0), at(1.0, 0.0)), slope(at(0.0, -1.0), at(0.0, 1.0)));
            let (ax, ay) = (spot.ax, spot.ay);
            ([dx * ax.0 + dy * ay.0, dx * ax.1 + dy * ay.1, 0.0], alpha(k, p))
        });
        Image { w, h, rgb: px.iter().flat_map(|s| normal_rgb(s[0], s[1])).collect() }
    }

    fn composite(
        &self,
        (w, h): (u32, u32),
        host: [f64; 3],
        paint: impl Fn(usize, &Spot, &Place) -> ([f64; 3], f64),
    ) -> Vec<[f64; 3]> {
        const SS: usize = 2;
        let (du, dv) = ((self.hi.0 - self.lo.0) / f64::from(w), (self.hi.1 - self.lo.1) / f64::from(h));
        let sample = du.max(dv) / SS as f64;
        let turn = self.host.turn();
        let mut out = Vec::with_capacity(w as usize * h as usize);
        for j in 0..h {
            let row = self.hi.1 - (f64::from(j) + 0.5) * dv;
            // the marks that this row meets
            let spots: Vec<(usize, &Spot)> = self
                .layers
                .iter()
                .enumerate()
                .flat_map(|(k, l)| l.iter().map(move |s| (k, s)))
                .filter(|(_, s)| (row - s.c.1).abs() <= s.ey + dv)
                .collect();
            for i in 0..w {
                let col = self.lo.0 + (f64::from(i) + 0.5) * du;
                let clear = spots.iter().all(|(_, s)| {
                    let ds = col - s.c.0;
                    let ds = if turn > 0.0 { ds - turn * (ds / turn).round() } else { ds };
                    ds.abs() > s.ex + du
                });
                if clear {
                    out.push(host);
                    continue;
                }
                let mut acc = [0.0f64; 3];
                for sj in 0..SS {
                    for si in 0..SS {
                        let off = |k: usize| (k as f64 + 0.5) / SS as f64 - 0.5;
                        let (s, t) = (col + off(si) * du, row - off(sj) * dv);
                        let mut c = host;
                        let p = self.host.on_sticker((s, t));
                        for (k, spot) in &spots {
                            let (x, y) = spot.local(s, t, turn, p);
                            let cover = spot.cover(x, y, sample);
                            if cover <= 0.0 {
                                continue;
                            }
                            let part = (x / spot.hw.max(1e-12), y / spot.hh.max(1e-12));
                            let place = Place { at: (x, y), part, on: Ground::Plane(&self.host, (s, t)) };
                            let (v, alpha) = paint(*k, spot, &place);
                            for n in 0..3 {
                                c[n] += (v[n] - c[n]) * cover * alpha;
                            }
                        }
                        for n in 0..3 {
                            acc[n] += c[n];
                        }
                    }
                }
                out.push(acc.map(|c| c / (SS * SS) as f64));
            }
        }
        out
    }
}

/// The layers of a [`Stack`] without their host.
///
/// The composite is affine in the value of the host: `c = paint + keep · host`. So the bake over
/// black gives `paint`, and the bake over white gives `keep`.
pub struct Sheet {
    w: usize,
    h: usize,
    texels: Vec<([f64; 3], f64)>,
}

impl Sheet {
    /// `paint` and `keep` at the raster coordinate `uv`, `v` down. Outside the raster there is
    /// only the host.
    fn at(&self, uv: [f64; 2]) -> ([f64; 3], f64) {
        if !uv.iter().all(|c| (0.0..=1.0).contains(c)) {
            return ([0.0; 3], 1.0);
        }
        let near = |c: f64, n: usize| {
            let c = (c * n as f64 - 0.5).clamp(0.0, (n - 1) as f64);
            (c as usize, (c as usize + 1).min(n - 1), c.fract())
        };
        let ((i0, i1, x), (j0, j1, y)) = (near(uv[0], self.w), near(uv[1], self.h));
        let mut out = ([0.0; 3], 0.0);
        for (i, j, w) in [
            (i0, j0, (1.0 - x) * (1.0 - y)),
            (i1, j0, x * (1.0 - y)),
            (i0, j1, (1.0 - x) * y),
            (i1, j1, x * y),
        ] {
            let (paint, keep) = self.texels[j * self.w + i];
            (0..3).for_each(|k| out.0[k] += w * paint[k]);
            out.1 += w * keep;
        }
        out
    }

    /// The value of the layers over a host of the value `host`.
    pub fn over(&self, uv: [f64; 2], host: [f64; 3]) -> [f64; 3] {
        let (paint, keep) = self.at(uv);
        [0, 1, 2].map(|k| paint[k] + keep * host[k])
    }

    /// The part of the host that shows.
    pub fn keep(&self, uv: [f64; 2]) -> f64 {
        self.at(uv).1
    }

    /// The value of the layers alone, the first of the three. It is 0 where the host shows.
    pub fn paint(&self, uv: [f64; 2]) -> f64 {
        let (paint, keep) = self.at(uv);
        if keep < 1.0 - 1e-6 { paint[0] / (1.0 - keep) } else { 0.0 }
    }

    /// All numbers of the sheet.
    pub fn values(&self) -> impl Iterator<Item = f64> + '_ {
        self.texels.iter().flat_map(|(p, k)| [p[0], p[1], p[2], *k])
    }
}

/// The normal texture of a host with decals: at each texel `keep` of the slope of `host`, and the
/// rest of the slope of `own`. A decal with no bumps is flat.
pub fn mix_normals(host: &Image, own: Option<&Image>, keep: &[[f64; 3]]) -> Image {
    let slope = |img: &Image, i: usize| {
        let c = [0, 1, 2].map(|k| f64::from(img.rgb[3 * i + k]) / 255.0 * 2.0 - 1.0);
        [-c[0] / c[2].max(1e-3), -c[1] / c[2].max(1e-3)]
    };
    let mut rgb = Vec::with_capacity(host.rgb.len());
    for (i, [k, ..]) in keep.iter().enumerate() {
        if *k >= 1.0 {
            rgb.extend_from_slice(&host.rgb[3 * i..3 * i + 3]);
            continue;
        }
        let (a, b) = (slope(host, i), own.map_or([0.0; 2], |o| slope(o, i)));
        rgb.extend(normal_rgb(k * a[0] + (1.0 - k) * b[0], k * a[1] + (1.0 - k) * b[1]));
    }
    Image { w: host.w, h: host.h, rgb }
}

/// The smallest range of the plane that holds the intervals `wide`, in the order of their
/// starts. On a wall of circumference `turn` it starts after the largest gap, and it is the
/// whole turn and a [`SEAM`] at each end when the gap is no wider than the seam.
fn extent(wide: &[P2], turn: f64) -> P2 {
    let end = wide.iter().fold(f64::MIN, |m, w| m.max(w.1));
    if turn == 0.0 {
        return (wide[0].0, end);
    }
    let seam = turn / TAU * SEAM;
    let (mut gap, mut from, mut reach) = (wide[0].0 + turn - end, wide[0].0, wide[0].1);
    for w in &wide[1..] {
        if w.0 - reach > gap {
            (gap, from) = (w.0 - reach, w.0);
        }
        reach = reach.max(w.1);
    }
    if gap <= seam {
        return (-0.5 * turn - seam, 0.5 * turn + seam);
    }
    (from, from + turn - gap)
}

/// A baked composite as an sRGB image.
pub fn color_image((w, h): (u32, u32), px: &[[f64; 3]]) -> Image {
    Image { w, h, rgb: px.iter().flat_map(|c| c.map(srgb)).collect() }
}

/// A baked composite as an image of linear values.
pub fn data_image((w, h): (u32, u32), px: &[[f64; 3]]) -> Image {
    Image { w, h, rgb: px.iter().flat_map(|c| c.map(linear8)).collect() }
}

/// The picture of an `image:` decal: it fills the footprint ONCE, and its alpha cuts the
/// mask (`render.py::_decal_image_nodes`).
pub struct Picture {
    pub w: u32,
    pub h: u32,
    /// `w · h · 4` bytes, RGBA, the top row first.
    pub rgba: Vec<u8>,
    pub decode: Decode,
    pub nearest: bool,
}

impl Picture {
    /// The colour and the alpha at the footprint point `(x, y)`, each in `-1..=1` with `y`
    /// up. Outside the picture the alpha is 0. The filter blends colour times alpha, so a
    /// transparent texel gives no fringe of its own colour.
    pub fn at(&self, x: f64, y: f64) -> ([f64; 3], f64) {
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

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const HOST: [f64; 3] = [0.3, 0.33, 0.38];
    const RED: [f64; 3] = [0.86, 0.14, 0.1];
    const BLUE: [f64; 3] = [0.1, 0.2, 0.9];

    /// A decal of colour `c` on the plane z = 0 or, with `r`, on the wall of radius `r` about z.
    /// Each mark is `(kind, x or angle, y or height, turn, hw, hh)`.
    fn decal(c: [f64; 3], r: f64, loops: Value, marks: &[(&str, [f64; 5])]) -> Decal {
        let marks: Vec<Value> = marks
            .iter()
            .map(|&(kind, [u, v, turn, hw, hh])| {
                let (cs, sn) = (turn.cos(), turn.sin());
                let (o, n, e) = if r > 0.0 {
                    let (c, s) = (u.cos(), u.sin());
                    ([r * c, r * s, v], [c, s, 0.0], ([-s, c, 0.0], [0.0, 0.0, 1.0]))
                } else {
                    ([u, v, 0.0], [0.0, 0.0, 1.0], ([1.0, 0.0, 0.0], [0.0, 1.0, 0.0]))
                };
                let mix = |a: f64, b: f64| -> Vec<f64> {
                    (0..3).map(|k| a * e.0[k] + b * e.1[k]).collect()
                };
                let mut m = json!({ "kind": kind, "o": o, "n": n, "tu": mix(cs, sn),
                                    "tv": mix(-sn, cs), "hw": hw, "hh": hh });
                if r > 0.0 {
                    m["radius"] = json!(r);
                }
                if kind == "region" {
                    m["loops"] = loops.clone();
                }
                m
            })
            .collect();
        let axis = if r > 0.0 { json!([0.0, 0.0, 1.0]) } else { Value::Null };
        Decal::read(&json!({ "marks": marks, "axis": axis }), &json!({ "base_colour": c }))
            .expect("a decal")
    }

    /// What a viewer shows at the corner UV `uv` of the baked stack.
    fn shown(decals: &[Decal], uv: [f64; 2]) -> [u8; 3] {
        let stack = Stack::new(decals);
        let (w, h) = stack.size(256);
        let px = stack.bake((w, h), HOST, |k, _| (decals[k].color, 1.0));
        let at = |t: f64, n: u32| ((t * f64::from(n)) as i64).clamp(0, i64::from(n) - 1) as usize;
        px[at(1.0 - uv[1], h) * w as usize + at(uv[0], w)].map(srgb)
    }

    /// The UV that the point `p` gets as the middle of a small triangle that faces `n`.
    fn uv_at(decals: &[Decal], p: Vec3, n: Vec3) -> [f64; 2] {
        let a = unit(cross(n, [0.3, 0.5, 0.8])).unwrap().map(|k| k * 1e-3);
        let b = cross(n, a);
        let tri = [0, 1, 2].map(|k| {
            let (s, c) = (TAU * f64::from(k) / 3.0).sin_cos();
            [0, 1, 2].map(|i| p[i] + c * a[i] + s * b[i])
        });
        let m = Mesh { pos: tri.to_vec(), tris: vec![[0, 1, 2]], ..Mesh::default() };
        let uv = Stack::new(decals).corner_uv(&m, &[0]);
        [0, 1].map(|i| (uv[0][i] + uv[1][i] + uv[2][i]) / 3.0)
    }

    fn colour(decals: &[Decal], p: Vec3, n: Vec3) -> [u8; 3] {
        shown(decals, uv_at(decals, p, n))
    }
    const UP: Vec3 = [0.0, 0.0, 1.0];

    #[test]
    fn each_mark_of_a_layout_shows_on_a_face_of_two_triangles() {
        let d = [decal(RED, 0.0, Value::Null, &[
            ("disc", [-0.2, 0.0, 0.0, 0.05, 0.05]),
            ("quad", [0.2, 0.1, PI / 2.0, 0.1, 0.02]),
        ])];
        // one big triangle: its corners interpolate to the same plane as the marks
        let m = Mesh {
            pos: vec![[-1.0, -1.0, 0.0], [3.0, -1.0, 0.0], [-1.0, 3.0, 0.0]],
            tris: vec![[0, 1, 2]],
            ..Mesh::default()
        };
        let uv = Stack::new(&d).corner_uv(&m, &[0]);
        let on = |x: f64, y: f64| {
            let (s, t) = ((x + 1.0) / 4.0, (y + 1.0) / 4.0);
            shown(&d, [0, 1].map(|i| uv[0][i] + s * (uv[1][i] - uv[0][i]) + t * (uv[2][i] - uv[0][i])))
        };
        assert_eq!(on(-0.2, 0.0), RED.map(srgb));
        assert_eq!(on(-0.24, 0.0), RED.map(srgb));
        assert_eq!(on(-0.2, 0.06), HOST.map(srgb));
        // the quad has a quarter turn: long in y and thin in x
        assert_eq!(on(0.2, 0.19), RED.map(srgb));
        assert_eq!(on(0.23, 0.1), HOST.map(srgb));
        assert_eq!(on(0.0, 0.0), HOST.map(srgb));
    }

    #[test]
    fn a_region_keeps_its_hole() {
        let ring = |r: f64| -> Vec<[f64; 2]> {
            (0..64).map(|i| TAU * f64::from(i) / 64.0).map(|a| [r * a.cos(), r * a.sin()]).collect()
        };
        let d = [decal(RED, 0.0, json!([ring(0.1), ring(0.04)]), &[
            ("region", [0.3, 0.0, 0.0, 0.1, 0.1]),
        ])];
        assert_eq!(colour(&d, [0.37, 0.0, 0.0], UP), RED.map(srgb));
        assert_eq!(colour(&d, [0.3, 0.0, 0.0], UP), HOST.map(srgb));
        assert_eq!(colour(&d, [0.42, 0.0, 0.0], UP), HOST.map(srgb));
    }

    #[test]
    fn a_wall_shows_its_marks_and_nothing_between_them() {
        for marks in [
            vec![("quad", [0.0, 0.0, 0.0, 0.1, 0.1])],
            vec![("quad", [3.0, 0.0, 0.0, 0.1, 0.1])],
            (0..6).map(|i| ("quad", [f64::from(i) * TAU / 6.0, 0.0, 0.0, 0.1, 0.1])).collect(),
        ] {
            let d = [decal(RED, 0.5, Value::Null, &marks)];
            for i in 0..200 {
                let a = (f64::from(i) + 0.5) * TAU / 200.0;
                let far = marks
                    .iter()
                    .map(|(_, m)| ((a - m[0]) - TAU * ((a - m[0]) / TAU).round()).abs() * 0.5)
                    .fold(f64::MAX, f64::min);
                if (far - 0.1).abs() < 0.01 {
                    continue;
                }
                let n = [a.cos(), a.sin(), 0.0];
                let want = if far < 0.1 { RED } else { HOST };
                assert_eq!(colour(&d, n.map(|k| k * 0.5), n), want.map(srgb), "at {a} of {marks:?}");
            }
        }
    }

    /// AF-390: two decals on one wall drew both at the place of the last one, and a decal wider
    /// than half of the wall stopped at half.
    #[test]
    fn two_decals_on_a_wall_keep_their_places_and_a_wide_one_is_whole() {
        let look = |d: &[Decal], a: f64| {
            let n = [a.cos(), a.sin(), 0.0];
            colour(d, n.map(|k| k * 0.1), n)
        };
        let (label, dot) = (0.75 * TAU, 0.3 * TAU);
        let green = [0.0, 0.3, 0.0];
        let two = [
            decal(RED, 0.1, Value::Null, &[("quad", [label, 0.0, 0.0, 0.06, 0.045])]),
            decal(green, 0.1, Value::Null, &[("disc", [dot, 0.0, 0.0, 0.03, 0.03])]),
        ];
        assert_eq!(look(&two, label + 0.5), RED.map(srgb));
        assert_eq!(look(&two, dot + 0.2), green.map(srgb));
        assert_eq!(look(&two, dot + 0.5), HOST.map(srgb));
        assert_eq!(look(&two, label + PI), HOST.map(srgb));
        let wide = [decal(RED, 0.1, Value::Null, &[("quad", [label, 0.0, 0.0, 0.31, 0.015])])];
        for i in 0..60 {
            assert_eq!(look(&wide, label - 3.0 + 0.1 * f64::from(i)), RED.map(srgb), "{i}");
        }
    }

    /// A triangle of a wall that crosses the back of the wall keeps its three corners together.
    #[test]
    fn a_triangle_on_the_seam_of_a_wall_does_not_span_the_raster() {
        let ring: Vec<_> =
            (0..8).map(|i| ("disc", [f64::from(i) * TAU / 8.0, 0.0, 0.0, 0.05, 0.05])).collect();
        for marks in [&ring[..1], &ring[..]] {
            let d = [decal(RED, 0.5, Value::Null, marks)];
            let p = |a: f64, z: f64| [0.5 * a.cos(), 0.5 * a.sin(), z];
            let m = Mesh {
                pos: vec![p(PI - 0.06, 0.0), p(PI + 0.06, 0.0), p(PI, 0.1)],
                tris: vec![[0, 1, 2]],
                ..Mesh::default()
            };
            let stack = Stack::new(&d);
            let uv = stack.corner_uv(&m, &[0]);
            let wide = (stack.hi.0 - stack.lo.0) * (uv[1][0] - uv[0][0]);
            assert!((wide - 0.06).abs() < 1e-9, "{wide}");
        }
    }

    /// The layers mix bottom first, each at its own place (`gallery/decal_placard` stacks five
    /// marks at four places on one face).
    #[test]
    fn a_point_of_the_plane_is_a_point_of_the_host() {
        let (n, tu) = (unit([0.3, 0.2, 1.0]).unwrap(), unit([1.0, 0.0, -0.3]).unwrap());
        let flat = Host::Flat([0.2, -0.4, 1.0], tu, cross(n, tu));
        let a = unit([0.1, 1.0, 0.2]).unwrap();
        let e1 = unit(cross(a, [1.0, 0.0, 0.0])).unwrap();
        let wall = Host::Wall([0.5, 0.1, 0.2], a, e1, cross(a, e1), 0.7);
        for host in [flat, wall] {
            for (s, t) in [(0.0, 0.0), (0.4, -0.2), (-1.3, 0.9), (1.9, 0.1)] {
                let (p, out) = host.point((s, t));
                let q = host.at(p);
                assert!((q.0 - s).abs() < 1e-12 && (q.1 - t).abs() < 1e-12, "{q:?} for {s} {t}");
                // the normal is square to the two tangents of the plane
                for d in [host.point((s + 1e-6, t)).0, host.point((s, t + 1e-6)).0] {
                    assert!((dot(sub(d, p), out) / 1e-6).abs() < 1e-5);
                }
                assert!((dot(out, out) - 1.0).abs() < 1e-12);
            }
        }
    }

    #[test]
    fn a_stack_shows_the_layer_below_and_frames_every_layer() {
        let at = |x: f64, r: f64| [("disc", [x, 0.0, 0.0, r, r])];
        let d = [
            decal(RED, 0.0, Value::Null, &at(0.0, 0.2)),
            decal(BLUE, 0.0, Value::Null, &at(0.0, 0.1)),
            decal(BLUE, 0.0, Value::Null, &at(0.5, 0.05)),
        ];
        assert_eq!(colour(&d, [0.0, 0.0, 0.0], UP), BLUE.map(srgb));
        assert_eq!(colour(&d, [0.15, 0.0, 0.0], UP), RED.map(srgb));
        assert_eq!(colour(&d, [0.5, 0.0, 0.0], UP), BLUE.map(srgb));
        assert_eq!(colour(&d, [0.35, 0.0, 0.0], UP), HOST.map(srgb));
        // the other side of the plate
        assert_eq!(uv_at(&d, [0.0; 3], [0.0, 0.0, -1.0]), OFF);
    }

    /// The alpha of a decal picture cuts the mask, and a transparent texel gives no fringe
    /// of its own colour. `u` runs to the right seen from outside, so a picture is not
    /// mirrored.
    #[test]
    fn the_alpha_of_a_decal_picture_cuts_it() {
        let rgba = [0, 255, 0, 0, 255, 0, 0, 255].to_vec();
        let im = Picture { w: 2, h: 1, rgba, decode: Decode::Srgb, nearest: false };
        assert_eq!(im.at(-0.9, 0.0), ([0.0; 3], 0.0));
        assert_eq!(im.at(0.9, 0.0), ([1.0, 0.0, 0.0], 1.0));
        assert_eq!(im.at(0.0, 0.0), ([1.0, 0.0, 0.0], 0.5));
        assert_eq!(im.at(1.1, 0.0).1, 0.0);
    }

    /// The masks of the marks give the raster of each host and each colour: the viewport shows
    /// this sum (`aitna-wasm/src/realize/masks.rs`).
    #[test]
    fn the_masks_of_a_stack_give_each_look() {
        let disc = |r: f64| [("disc", [0.0, 0.0, 0.0, r, r])];
        let d = [
            decal(RED, 0.0, Value::Null, &disc(0.2)),
            decal(BLUE, 0.0, Value::Null, &[("quad", [0.05, 0.0, 0.4, 0.11, 0.06])]),
            decal(RED, 0.0, Value::Null, &disc(0.03)),
        ];
        let (stack, size) = (Stack::new(&d), (64, 64));
        // the first and the last one have one material
        let of = [0, 1, 0];
        let masks = data_image(size, &stack.bake(size, [0.0; 3], |k, _| {
            ([0, 1, 2].map(|m| f64::from(u8::from(of[k] == m))), 1.0)
        }));
        for host in [HOST, [1.0; 3], [0.24, 0.028, 0.014]] {
            for paint in [[RED, BLUE], [[0.95, 0.72, 0.06], [0.0; 3]]] {
                let want = color_image(size, &stack.bake(size, host, |k, _| (paint[of[k]], 1.0)));
                for (w, want) in masks.rgb.chunks(3).zip(want.rgb.chunks(3)) {
                    let w = [w[0], w[1]].map(|b| f64::from(b) / 255.0);
                    for k in 0..3 {
                        let c = (1.0 - w[0] - w[1]) * host[k] + w[0] * paint[0][k] + w[1] * paint[1][k];
                        // half a level of each mask, and half an sRGB level, which is 1.14 of 255 at white
                        assert!((c - Decode::Srgb.value(want[k])).abs() <= (0.5 + 0.5 + 1.15) / 255.0);
                    }
                }
            }
        }
    }

    /// The grid of [`Field`] is only a shortcut: near the outline it is [`distance`] itself.
    #[test]
    fn the_grid_of_an_outline_agrees_with_the_distance() {
        let star: Vec<P2> = (0..10)
            .map(|i| (TAU * f64::from(i) / 10.0, if i % 2 == 0 { 0.1 } else { 0.03 }))
            .map(|(a, r)| (r * a.cos(), r * a.sin()))
            .collect();
        let loops: Rc<Loops> = Rc::new(vec![star]);
        let f = Field::new(&loops, 0.1, 0.1);
        for i in 0..400 {
            let (x, y) = (f64::from(i % 20) * 0.011 - 0.105, f64::from(i / 20) * 0.011 - 0.105);
            let (got, want) = (f.at(x, y, 1e-4), distance(&loops, x, y));
            assert!(got.signum() == want.signum(), "{x} {y}: {got} {want}");
            assert!(want.abs() > f.band || (got - want).abs() < 1e-15, "{x} {y}: {got} {want}");
        }
    }
}
