//! Where the parts of a compiled model are, for `aitna measure`.
//!
//! The box of a part is that of its mesh at the detail `standard`, in the frame of the world. A
//! round part is therefore a little smaller here than its exact shape. The place of a seat is
//! exact: it comes from the compiler and not from the mesh ([`crate::ir::Seat`]).

use std::collections::HashMap;

use aitna_measure::bounds::bounds_of_points;
use aitna_measure::norm::dist3;
use aitna_measure::triangles::{nearest, Triangle};
use serde_json::{json, Map, Value};

use crate::anim::joints_of;
use crate::ir::{AssetIR, JointNode, PartNode};
use crate::mat4::{DirLaw, Mat4};
use crate::mesh::Mesh;
use crate::rigmath::JointKind;

pub use aitna_measure::bounds::Bounds;

/// One part of the model.
#[derive(Clone, Debug)]
pub struct Row {
    /// The name of the part: `arm.tip` for the part `tip` of the instance `arm`.
    pub part: String,
    /// The joint that moves the part.
    pub joint: Option<String>,
    /// The part that this part, or its instance, has its seat on.
    pub host: Option<String>,
    /// `Err` says why the part has no box.
    pub bounds: Result<Bounds, String>,
}

/// One seat, at the pose of the measurement.
#[derive(Clone, Debug)]
pub struct Landed {
    pub seat: crate::ir::Seat,
    pub point: [f64; 3],
    pub normal: [f64; 3],
}

/// The place where two parts are nearest.
#[derive(Clone, Debug)]
pub struct Between {
    pub from: String,
    pub to: String,
    /// The nearest points, the first on `from`.
    pub at: ([f64; 3], [f64; 3]),
    /// How deep the two are in each other, when they share volume.
    pub depth: Option<f64>,
}

#[derive(Clone, Debug)]
pub struct Measurement {
    pub parts: Vec<Row>,
    pub seats: Vec<Landed>,
    pub between: Option<Between>,
}

/// Split `values` into the params of the shape (`declared`) and the rest, which can only be
/// degrees of freedom of joints.
pub fn split(values: Map<String, Value>, declared: &[&str]) -> (Map<String, Value>, Map<String, Value>) {
    values.into_iter().partition(|(k, _)| declared.contains(&k.as_str()))
}

/// An id as an author writes it: `arm.tip` for `arm::tip`, and `legs.0.post` for `legs::0__post`.
/// No authored name starts with a digit, so a number before `__` is always that of a copy.
fn authored(id: &str) -> String {
    let word = |w: &str| {
        let (mut out, mut rest) = (String::new(), w);
        while let Some((n, more)) = rest.split_once("__").filter(|(n, _)| n.bytes().all(|b| b.is_ascii_digit())) {
            out += n;
            out.push('.');
            rest = more;
        }
        out + rest
    };
    id.split("::").map(word).collect::<Vec<_>>().join(".")
}

/// The name of the degree of freedom as an author writes it: `arm.bend`.
fn dof_name(j: &JointNode) -> Option<String> {
    j.dof.as_deref().map(authored)
}

/// The value of each joint that `values` sets, in the unit of `rest`. `declared` has the names
/// of the params, for the message about a name that is neither.
pub fn dofs(ir: &AssetIR, values: &Map<String, Value>, declared: &[&str]) -> Result<HashMap<String, f64>, String> {
    let mut out = HashMap::new();
    for (name, value) in values {
        let named: Vec<&JointNode> =
            ir.joints.iter().filter(|j| dof_name(j).as_deref() == Some(&authored(name))).collect();
        if named.is_empty() {
            let free: Vec<String> = ir.joints.iter().filter(|j| j.drivers.is_empty()).filter_map(dof_name).collect();
            let names: Vec<&str> = declared.iter().copied().chain(free.iter().map(String::as_str)).collect();
            return Err(match crate::nearest_name(name, &names) {
                Some(near) => format!("no param or joint value has the name `{name}`; did you mean `{near}`?"),
                None if names.is_empty() => format!("no param has the name `{name}`; the shape has none"),
                None => format!("no param or joint value has the name `{name}`; there are {}", names.join(", ")),
            });
        }
        let Some(v) = value.as_f64() else { return Err(format!("`{name}` takes a number, not {value}")) };
        for j in named {
            if !j.drivers.is_empty() {
                let by = j.drivers.join("`, `");
                return Err(format!("the joint `{}` takes `{name}` from `{by}`: set that param", authored(&j.id)));
            }
            if let Some([lo, hi]) = j.domain.as_deref() {
                let (lo, hi) = (lo / j.dof_scale, hi / j.dof_scale);
                let slack = 1e-9 * (hi - lo).abs();
                if v < lo.min(hi) - slack || v > lo.max(hi) + slack {
                    return Err(format!("`{name}` = {v} is outside its range {lo}..{hi}"));
                }
            }
            out.insert(j.id.clone(), v * j.dof_scale);
        }
    }
    Ok(out)
}

/// The parts that `name` selects: a part, an instance with each of its parts, or a part of an
/// instance (`arm.tip`, or `arm__tip` as in a mesh).
fn selects(name: &str, id: &str) -> bool {
    let key = |s: &str| s.replace("::", "__").replace('.', "__");
    let (name, id) = (key(name), key(id));
    id == name || id.strip_prefix(&name).is_some_and(|rest| rest.starts_with("__"))
}

/// An error with the list of the parts for a name that selects none.
fn known(ir: &AssetIR, names: &[&str]) -> Result<(), String> {
    for name in names {
        if !ir.parts.iter().any(|p| selects(name, &p.id)) {
            let ids: Vec<String> = ir.parts.iter().map(|p| authored(&p.id)).collect();
            let ids: Vec<&str> = ids.iter().map(String::as_str).collect();
            let near = crate::nearest_name(name, &ids).map_or(String::new(), |n| format!("; did you mean `{n}`?"));
            return Err(format!("no part has the name `{name}`{near}\nthe parts are {}", ids.join(", ")));
        }
    }
    Ok(())
}

/// Measure the parts that `only` names, or all of them, with the joints at `dofs`.
pub fn measure(ir: &AssetIR, dofs: &HashMap<String, f64>, only: &[&str]) -> Result<Measurement, String> {
    known(ir, only)?;
    let wanted = |id: &str| only.is_empty() || only.iter().any(|n| selects(n, id));
    let worlds = worlds(ir, dofs);
    let row = |p: &PartNode| Row {
        part: authored(&p.id),
        joint: p.owner.as_deref().map(authored),
        host: p.attach_parent.as_deref().map(authored),
        bounds: bounds(p, worlds.get(&p.id)),
    };
    let seats = ir.seats.iter().filter(|s| wanted(&s.part) || ir.parts.iter().any(|p| selects(&s.part, &p.id) && wanted(&p.id)));
    let landed = |s: &crate::ir::Seat| {
        let m = world_of_seat(ir, &worlds, &s.part);
        Landed { seat: s.clone(), point: m.xform_point(s.point), normal: unit(m.xform_dir(s.normal, DirLaw::Vector)) }
    };
    let mut seats: Vec<Landed> = seats.map(landed).collect();
    seats.sort_by_key(|l| (l.seat.line, l.seat.copy));
    Ok(Measurement {
        parts: ir.parts.iter().filter(|p| wanted(&p.id)).map(row).collect(),
        seats,
        between: None,
    })
}

/// The pose of each part that a joint moves.
fn worlds(ir: &AssetIR, dofs: &HashMap<String, f64>) -> HashMap<String, Mat4> {
    let owner: HashMap<String, String> =
        ir.parts.iter().filter_map(|p| Some((p.id.clone(), p.owner.clone()?))).collect();
    let mut joints = joints_of(ir);
    if !joints.iter().any(|j| j.kind == JointKind::Travel && dofs.contains_key(&j.id)) {
        // the place that `aitna realize` and an export give at rest
        for j in &mut joints {
            j.rest = dofs.get(&j.id).copied().unwrap_or(j.rest);
        }
        return crate::realize::rest_part_worlds(&joints, &owner);
    }
    crate::rigmath::part_worlds(&joints, &owner, dofs)
}

/// The pose of what carries `part`. For an instance that is the joint above its own rig.
fn world_of_seat(ir: &AssetIR, worlds: &HashMap<String, Mat4>, part: &str) -> Mat4 {
    if let Some(m) = worlds.get(part) {
        return m.clone();
    }
    let inside = format!("{part}::");
    // a part that no joint of the instance moves goes with what carries the instance
    let fixed = ir.parts.iter().find(|p| {
        p.id.starts_with(&inside) && !p.owner.as_ref().is_some_and(|o| o.starts_with(&inside))
    });
    fixed.and_then(|p| worlds.get(&p.id)).cloned().unwrap_or(Mat4::IDENT)
}

fn unit(v: [f64; 3]) -> [f64; 3] {
    let n = libm::sqrt(v[0] * v[0] + v[1] * v[1] + v[2] * v[2]);
    // `+ 0.0` takes the sign from a zero
    if n > 0.0 { v.map(|x| x / n + 0.0) } else { v }
}

fn mesh_of(p: &PartNode, world: Option<&Mat4>) -> Result<Mesh, String> {
    let built = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| crate::realize::realize_part(&p.geo, &p.curves)));
    let mut mesh = match built {
        Ok(Ok(Some(m))) if !m.pos.is_empty() => m,
        Ok(Ok(_)) => return Err("no mesh".into()),
        Ok(Err(why)) => return Err(why),
        Err(_) => return Err("the mesh of this part fails: this is a defect of Aitna".into()),
    };
    if let Some(w) = world {
        mesh.transform(w);
    }
    Ok(mesh)
}

fn bounds(p: &PartNode, world: Option<&Mat4>) -> Result<Bounds, String> {
    let (lo, hi) = bounds_of_points(&mesh_of(p, world)?.pos).ok_or("no mesh")?;
    // `+ 0.0` takes the sign from a zero
    Ok((lo.map(|x| x + 0.0), hi.map(|x| x + 0.0)))
}

/// The nearest points of the parts that `from` names and those that `to` names.
pub fn between(ir: &AssetIR, dofs: &HashMap<String, f64>, from: &str, to: &str) -> Result<Between, String> {
    known(ir, &[from, to])?;
    let worlds = worlds(ir, dofs);
    let side = |name: &str| -> Result<Vec<Mesh>, String> {
        let mut out = Vec::new();
        for p in ir.parts.iter().filter(|p| selects(name, &p.id)) {
            match mesh_of(p, worlds.get(&p.id)) {
                Ok(m) => out.push(m),
                Err(why) if why == "no mesh" => {}
                Err(why) => return Err(format!("`{}` has no mesh: {why}", authored(&p.id))),
            }
        }
        if out.is_empty() {
            return Err(format!("`{name}` has no mesh, so it has no distance to a part"));
        }
        Ok(out)
    };
    if let Some(p) = ir.parts.iter().find(|p| selects(from, &p.id) && selects(to, &p.id)) {
        return Err(format!("`--from {from}` and `--to {to}` both name the part `{}`", authored(&p.id)));
    }
    let (a, b) = (side(from)?, side(to)?);
    let depth = a.iter().flat_map(|a| b.iter().filter_map(move |b| crate::review::depth_shared(a, b))).reduce(f64::max);
    let surface = |all: &[Mesh]| -> Vec<Triangle> {
        all.iter().flat_map(|m| m.tris.iter().map(|t| t.map(|i| m.pos[i as usize]))).collect()
    };
    let at = nearest(&surface(&a), &surface(&b)).ok_or("a part has no triangles")?;
    Ok(Between { from: from.into(), to: to.into(), at, depth })
}

fn size((lo, hi): &Bounds) -> [f64; 3] {
    [0, 1, 2].map(|k| hi[k] - lo[k])
}

/// The numbers of a point in metres, to a tenth of a millimetre or finer for a small model.
fn point(p: &[f64; 3], digits: usize) -> String {
    let zero = 0.5 * libm::pow(10.0, -(digits as f64));
    let one = |x: f64| format!("{:.digits$}", if x.abs() < zero { 0.0 } else { x });
    p.map(one).join(" ")
}

impl Between {
    /// The distance of the two surfaces, and 0 for parts that touch or share volume.
    pub fn gap(&self) -> f64 {
        if self.depth.is_some() { 0.0 } else { dist3(self.at.0, self.at.1) }
    }

    fn text(&self, digits: usize, size: f64) -> String {
        let (at, one) = (|p: &[f64; 3]| point(p, digits), |x: f64| format!("{x:.digits$}"));
        let says = match self.depth {
            // the boolean and the kernels round a point to 1e-7 of its size
            Some(d) if d > 1e-6 * size => format!("pass through each other, {} deep", one(d)),
            _ if self.gap() <= 1e-6 * size => format!("touch at {}", at(&self.at.0)),
            _ => format!("are {} apart, from {} to {}", one(self.gap()), at(&self.at.0), at(&self.at.1)),
        };
        format!("`{}` and `{}` {says}\n", self.from, self.to)
    }
}

impl Measurement {
    /// The box of all the rows that have one.
    pub fn whole(&self) -> Option<Bounds> {
        self.parts.iter().filter_map(|r| r.bounds.as_ref().ok().copied()).reduce(|a, b| {
            ([0, 1, 2].map(|k| a.0[k].min(b.0[k])), [0, 1, 2].map(|k| a.1[k].max(b.1[k])))
        })
    }

    /// A part whose mesh cannot be made. A path is no solid and has no mesh, and that is no failure.
    pub fn failed(&self) -> bool {
        self.parts.iter().any(|r| r.bounds.as_ref().is_err_and(|why| why != "no mesh"))
    }

    pub fn to_json(&self) -> Value {
        let of = |b: &Bounds| json!({"min": b.0, "max": b.1, "size": size(b)});
        let parts: Vec<Value> = self
            .parts
            .iter()
            .map(|r| {
                let mut v = match &r.bounds {
                    Ok(b) => of(b),
                    Err(why) => json!({ "error": why }),
                };
                v["part"] = json!(r.part);
                v["joint"] = json!(r.joint);
                v["on"] = json!(r.host);
                v
            })
            .collect();
        let seats: Vec<Value> = self
            .seats
            .iter()
            .map(|l| {
                json!({"part": l.seat.part, "copy": l.seat.copy, "on": l.seat.host, "joint": l.seat.joint,
                       "line": l.seat.line, "at": l.point, "normal": l.normal})
            })
            .collect();
        json!({
            "from": "mesh", "geometry_detail": "standard", "unit": "m",
            "parts": parts, "seats": seats, "all": self.whole().as_ref().map(of),
            "between": self.between.as_ref().map(|b| {
                json!({"from": b.from, "to": b.to, "gap": b.gap(), "at": [b.at.0, b.at.1], "depth": b.depth})
            }),
        })
    }

    /// The tables that a person reads.
    pub fn text(&self) -> String {
        let far = self.whole().map_or(1.0, |b| size(&b).into_iter().fold(0.0, f64::max));
        let digits = if far < 0.1 { 5 } else { 4 };
        let mut rows = vec![["part", "min x y z", "max x y z", "size x y z", "moves with", "sits on"].map(String::from)];
        for r in &self.parts {
            let [a, b, c] = match &r.bounds {
                Ok(b) => [point(&b.0, digits), point(&b.1, digits), point(&size(b), digits)],
                Err(why) => [format!("({why})"), String::new(), String::new()],
            };
            let of = |o: &Option<String>| o.clone().unwrap_or("-".into());
            rows.push([r.part.clone(), a, b, c, of(&r.joint), of(&r.host)]);
        }
        if let Some(b) = self.whole().filter(|_| self.parts.len() > 1) {
            rows.push(["(all)".into(), point(&b.0, digits), point(&b.1, digits), point(&size(&b), digits), String::new(), String::new()]);
        }
        let mut out = "Metres. The boxes come from the mesh at the standard detail.\n\n".to_string();
        out += &table(&rows);
        if !self.seats.is_empty() {
            let mut rows = vec![["seat", "part", "sits on", "at x y z", "faces x y z", "line"].map(String::from)];
            for l in &self.seats {
                let s = &l.seat;
                rows.push([
                    s.joint.as_ref().map_or("attach".into(), |j| format!("joint {j}")),
                    s.copy.map_or(s.part.clone(), |i| format!("{} copy {i}", s.part)),
                    s.host.clone().unwrap_or("-".into()),
                    point(&l.point, digits),
                    point(&l.normal, 3),
                    s.line.to_string(),
                ]);
            }
            out += "\n";
            out += &table(&rows);
        }
        if let Some(b) = &self.between {
            out += "\n";
            out += &b.text(digits, far);
        }
        out
    }
}

fn table<const N: usize>(rows: &[[String; N]]) -> String {
    let wide: Vec<usize> = (0..N).map(|k| rows.iter().map(|r| r[k].chars().count()).max().unwrap_or(0)).collect();
    let mut out = String::new();
    for r in rows {
        let line: Vec<String> = r.iter().zip(&wide).map(|(c, w)| format!("{c:<w$}")).collect();
        out += line.join("  ").trim_end();
        out.push('\n');
    }
    out
}
