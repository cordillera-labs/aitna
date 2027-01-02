//! `W-GRAIN-ACROSS`: a long piece of wood whose lines run across it. The twin is `aitna/grain.py`,
//! and `tests/grain_across_cases.json` holds both to one table.
//!
//! A wood is a material with a `rings` pattern, and the normal of the frame of that pattern is its
//! trunk. The rule reads each separate piece of a part in the space of the pattern, so a copy and an
//! instance count with the grain that they carry. It measures the surface, and no triangle count.
use std::collections::{BTreeMap, HashMap};

use serde_json::Value;

use super::{obj_name, without_copy_index, Advisory};
use crate::ir::AssetIR;
use crate::mat4::Vec3;

/// The long side of a piece, in units of its next side (DECISIONS, round r63).
const LONG: f64 = 4.0;
/// `std/materials.aitna`: the origin and the normal of `along_x`, `along_y` and `along_z`.
const TRUNKS: [(Vec3, Vec3); 3] = [
    ([0.0, 0.03, -0.09], [1.0, 0.035, 0.02]),
    ([0.03, 0.0, -0.09], [0.035, 1.0, 0.02]),
    ([0.03, -0.09, 0.0], [0.02, 0.035, 1.0]),
];
const WOODS: [&str; 8] = ["walnut", "oak", "red_oak", "maple", "cherry", "ash", "white_pine", "teak"];

/// The trunk of the wood on a part, and the name of the material.
#[derive(Clone, PartialEq)]
pub struct Wood {
    pub origin: Vec3,
    pub trunk: Vec3,
    pub label: String,
}

/// The long pieces of one built part.
pub type Found = (String, Vec<Long>);

/// A piece that is long.
#[derive(Clone, Copy)]
pub struct Long {
    length: f64,
    ratio: f64,
    axis: Vec3,
    across: bool,
}

fn dot(a: Vec3, b: Vec3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: Vec3, b: Vec3) -> Vec3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn sub(a: Vec3, b: Vec3) -> Vec3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn unit(a: Vec3) -> Vec3 {
    let n = dot(a, a).sqrt();
    if n > 0.0 { a.map(|c| c / n) } else { [0.0; 3] }
}

/// The first index with the largest value.
fn first_max(v: Vec3) -> usize {
    (1..3).fold(0, |k, i| if v[i] > v[k] { i } else { k })
}

fn first_rings(tex: &Value) -> Option<(Vec3, Vec3)> {
    if tex["pattern"] == "rings" {
        let at = |i: usize, k: usize| tex["frame"][i][k].as_f64();
        let row = |i: usize| Some([at(i, 0)?, at(i, 1)?, at(i, 2)?]);
        return Some((row(0)?, row(1)?));
    }
    tex["args"].as_array()?.iter().find_map(first_rings)
}

fn wood_of(material: &Value) -> Option<Wood> {
    let (origin, trunk) = first_rings(&material["base_colour"])?;
    Some(Wood { origin, trunk, label: material["label"].as_str().unwrap_or_default().to_string() })
}

/// Does `fracture` make this part? Its pieces come from one block, so the lines go through all of
/// them, as they do in a broken board.
fn broken(geo: &Value) -> bool {
    match geo {
        Value::Object(o) => o.get("$").is_some_and(|k| k == "Fracture") || o.values().any(broken),
        Value::Array(a) => a.iter().any(broken),
        _ => false,
    }
}

/// The finishes that cover a part whole, the strongest last, each with the parts that it covers. A
/// finish of a face goes on top, and it is not the material of the part.
pub fn whole(ir: &AssetIR) -> Vec<(&Value, Vec<String>)> {
    let mut ordered: Vec<&Value> = ir.finishes.iter().collect();
    ordered.sort_by_key(|f| f["specificity"].as_i64().unwrap_or(0));
    let names: Vec<String> = ir.parts.iter().map(|p| obj_name(&p.id)).collect();
    let covered = |f: &Value| {
        let target = |i: usize| f["target"][i].as_str().map(obj_name);
        let name = match f["target"][0].as_str()? {
            "all" => return Some(names.clone()),
            "part" => target(1)?,
            "subpart" => format!("{}__{}", target(1)?, target(2)?),
            _ => return None,
        };
        let under = format!("{name}__");
        let own = names.contains(&name);
        let takes = |part: &&String| if own { **part == name } else { part.starts_with(&under) };
        Some(names.iter().filter(takes).cloned().collect())
    };
    ordered.into_iter().filter_map(|f| Some((f, covered(f)?))).collect()
}

/// The wood of each part. A list of materials counts when each one has the same trunk.
pub fn woods(ir: &AssetIR) -> HashMap<String, Wood> {
    let mut out: HashMap<String, Wood> = HashMap::new();
    for (f, parts) in whole(ir) {
        let mut all = f["cycle"].as_array().into_iter().flatten().map(wood_of);
        let wood = match all.next() {
            None => wood_of(&f["material"]),
            Some(first) => first.filter(|w| all.all(|o| o.is_some_and(|o| o.trunk == w.trunk))),
        };
        for part in parts {
            match &wood {
                Some(w) => drop(out.insert(part, w.clone())),
                None => drop(out.remove(&part)),
            }
        }
    }
    for p in ir.parts.iter().filter(|p| broken(&p.geo)) {
        out.remove(&obj_name(&p.id));
    }
    out
}

/// The triangles of each separate piece. Corners within a micrometre are one vertex, so a kernel
/// that repeats its vertices gives the same pieces.
fn pieces(pos: &[Vec3], tris: &[[u32; 3]]) -> Vec<Vec<usize>> {
    let mut ids: HashMap<[i64; 3], usize> = HashMap::new();
    let mut par: Vec<usize> = Vec::new();
    let at: Vec<usize> = pos
        .iter()
        .map(|p| {
            *ids.entry(p.map(|c| (c * 1e6 + 0.5).floor() as i64)).or_insert_with(|| {
                par.push(par.len());
                par.len() - 1
            })
        })
        .collect();
    fn find(par: &mut [usize], mut a: usize) -> usize {
        while par[a] != a {
            par[a] = par[par[a]];
            a = par[a];
        }
        a
    }
    for t in tris {
        for &v in &t[1..] {
            let (a, b) = (find(&mut par, at[t[0] as usize]), find(&mut par, at[v as usize]));
            par[a.max(b)] = a.min(b);
        }
    }
    let mut out: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for (i, t) in tris.iter().enumerate() {
        out.entry(find(&mut par, at[t[0] as usize])).or_default().push(i);
    }
    out.into_values().collect()
}

/// The direction in which the surface is longest: the first principal axis. It holds for a piece
/// that is much longer than wide, and for another piece the rule needs none.
fn long_axis(tris: &[[Vec3; 3]]) -> Option<Vec3> {
    let (mut area, mut mid) = (0.0, [0.0; 3]);
    let mut mids: Vec<(f64, Vec3)> = Vec::with_capacity(3 * tris.len());
    for &[a, b, c] in tris {
        let n = cross(sub(b, a), sub(c, a));
        let w = dot(n, n).sqrt() / 2.0;
        area += w;
        for (p, q) in [(a, b), (b, c), (c, a)] {
            // the mid-points give a square exactly
            let m = [0, 1, 2].map(|k| (p[k] + q[k]) / 2.0);
            mids.push((w, m));
            (0..3).for_each(|k| mid[k] += w * m[k] / 3.0);
        }
    }
    if area <= 0.0 {
        return None;
    }
    let mid = mid.map(|x| x / area);
    let mut cov = [[0.0; 3]; 3];
    for (w, m) in mids {
        let d = sub(m, mid);
        for i in 0..3 {
            for j in 0..3 {
                cov[i][j] += w * d[i] * d[j];
            }
        }
    }
    let k = first_max([cov[0][0], cov[1][1], cov[2][2]]);
    let mut v = [0, 1, 2].map(|i| if i == k { 1.0 } else { 0.0 });
    for _ in 0..60 {
        v = unit(cov.map(|row| dot(row, v)));
    }
    (dot(v, v) > 0.0).then_some(v)
}

fn hull(mut pts: Vec<[f64; 2]>) -> Vec<[f64; 2]> {
    pts.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    pts.dedup();
    if pts.len() < 3 {
        return pts;
    }
    let half = |ps: &mut dyn Iterator<Item = &[f64; 2]>| {
        let mut out: Vec<[f64; 2]> = Vec::new();
        for &p in ps {
            while let [.., a, b] = out[..] {
                if (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0]) > 0.0 {
                    break;
                }
                out.pop();
            }
            out.push(p);
        }
        out.pop();
        out
    };
    let mut out = half(&mut pts.iter());
    out.extend(half(&mut pts.iter().rev()));
    out
}

/// The longer side of the smallest rectangle round `pts`, seen along `axis`.
fn width(pts: &[Vec3], axis: Vec3) -> f64 {
    let k = first_max(axis.map(|c| -c.abs()));
    let u = unit(cross(axis, [0, 1, 2].map(|i| if i == k { 1.0 } else { 0.0 })));
    let w = cross(axis, u);
    let hull = hull(pts.iter().map(|&p| [dot(p, u), dot(p, w)]).collect());
    let mut best: Option<(f64, f64)> = None;
    for (i, a) in hull.iter().enumerate() {
        let b = hull[(i + 1) % hull.len()];
        let (x, y) = (b[0] - a[0], b[1] - a[1]);
        let n = x.hypot(y);
        if n <= 1e-9 {
            continue;
        }
        let (x, y) = (x / n, y / n);
        let span = |f: &dyn Fn(&[f64; 2]) -> f64| {
            let (lo, hi) = hull.iter().map(f).fold((f64::MAX, f64::MIN), |(l, h), c| (l.min(c), h.max(c)));
            hi - lo
        };
        let (s, t) = (span(&|p| p[0] * x + p[1] * y), span(&|p| p[1] * x - p[0] * y));
        if best.is_none_or(|(area, _)| s * t < area * (1.0 - 1e-6)) {
            best = Some((s * t, s.max(t)));
        }
    }
    best.map_or(0.0, |(_, side)| side)
}

/// The long pieces. `tex` holds the three corners of each triangle in the space of the pattern.
pub fn measure(pos: &[Vec3], tris: &[[u32; 3]], tex: &[[Vec3; 3]], trunk: Vec3) -> Vec<Long> {
    let mut out = Vec::new();
    for idx in pieces(pos, tris) {
        let surf: Vec<[Vec3; 3]> = idx.iter().map(|&i| tex[i]).collect();
        let Some(axis) = long_axis(&surf) else { continue };
        let pts = surf.concat();
        let along = pts.iter().map(|&p| dot(p, axis));
        let (lo, hi) = along.fold((f64::MAX, f64::MIN), |(l, h), c| (l.min(c), h.max(c)));
        let (length, width) = (hi - lo, width(&pts, axis));
        if length <= 0.0 || length < LONG * width * (1.0 - 1e-4) {
            continue;
        }
        let big = first_max(axis.map(f64::abs));
        let axis = if axis[big] < 0.0 { axis.map(|c| -c) } else { axis };
        let across = dot(axis, unit(trunk)).abs() < 0.5f64.sqrt();
        out.push(Long { length, ratio: length / width, axis, across });
    }
    out
}

fn way(v: Vec3) -> (Option<usize>, String) {
    let big = first_max(v.map(f64::abs));
    if v[big].abs() > 0.966 {
        // 15 degrees
        return (Some(big), ["X", "Y", "Z"][big].into());
    }
    let [x, y, z] = v.map(|c| (c * 100.0).round() / 100.0 + 0.0);
    (None, format!("({x:.2}, {y:.2}, {z:.2})"))
}

fn frame(origin: Vec3, normal: Vec3) -> String {
    let text = |[x, y, z]: Vec3| format!("({x}, {y}, {z})");
    format!("frame(origin: {}, normal: {})", text(origin), text(normal))
}

/// The row of one authored part. `names` are its copies that have the fault, and `found` are the
/// long pieces of all its copies.
fn advisory(part: &str, names: Vec<String>, found: &[Long], wood: &Wood, module: &str) -> Option<Advisory> {
    let trunk = unit(wood.trunk);
    let length = found.iter().filter(|f| f.across).map(|f| f.length).fold(0.0, f64::max);
    let Long { ratio, axis, .. } = *found.iter().find(|f| f.across && f.length >= length * (1.0 - 1e-6))?;
    let leaf = part.rsplit("__").next().unwrap_or(part);
    let (key, along) = way(axis);
    let normal = key.map_or(axis.map(|c| (c * 1000.0).round() / 1000.0 + 0.0), |k| TRUNKS[k].1);
    let near = |a: Vec3, b: Vec3| (0..3).all(|i| (a[i] - b[i]).abs() < 1e-6);
    let known = WOODS.contains(&wood.label.as_str())
        && TRUNKS.iter().any(|&(o, n)| near(o, wood.origin) && near(unit(n), trunk));
    let frame = frame(TRUNKS[first_max(axis.map(f64::abs))].0, normal);
    let fix = if found.iter().any(|f| dot(f.axis, unit(normal)).abs() < 0.5f64.sqrt()) {
        "Its pieces lie in two directions, and one trunk cannot follow both. Make the piece a `shape` with this \
         `finish`, and place that: the grain turns with each copy."
            .to_string()
    } else if known {
        let trunk = key.map_or(frame, |k| format!("{module}.along_{}", ["x", "y", "z"][k]));
        format!("Write `finish {leaf} with: {module}.{}({trunk})`.", wood.label)
    } else {
        format!(
            "Give this part a second material of the same wood, with the trunk `{frame}`. One function with the \
             trunk as a param can make both."
        )
    };
    Some(Advisory {
        code: "W-GRAIN-ACROSS".into(),
        parts: names,
        msg: format!(
            "the lines of the wood run across the long side of part '{part}': the trunk points along {}, \
             and the part is {length:.3} long along {along}, {ratio:.1} times its width. {fix}",
            way(trunk).1
        ),
    })
}

/// The name under which `src` imports the library of materials.
fn module_of(src: &str) -> &str {
    let name = src.lines().find_map(|l| {
        let mut w = l.split_whitespace();
        (w.next() == Some("import") && w.next() == Some("std") && w.next() == Some("\"materials\"")
            && w.next() == Some("as")).then(|| w.next())?
    });
    name.unwrap_or("mat")
}

/// One row for each authored part, also when it has many copies.
pub fn advisories(found: &[Found], woods: &HashMap<String, Wood>, src: &str) -> Vec<Advisory> {
    let mut groups: Vec<(String, Vec<&Found>)> = Vec::new();
    for one in found {
        let part = without_copy_index(&one.0);
        match groups.iter_mut().find(|(p, g)| *p == part && woods[&g[0].0] == woods[&one.0]) {
            Some((_, g)) => g.push(one),
            None => groups.push((part, vec![one])),
        }
    }
    let row = |(part, g): &(String, Vec<&Found>)| {
        let names = g.iter().filter(|o| o.1.iter().any(|f| f.across)).map(|o| o.0.clone()).collect();
        let all: Vec<Long> = g.iter().flat_map(|o| o.1.iter().copied()).collect();
        advisory(part, names, &all, &woods[&g[0].0], module_of(src))
    };
    groups.iter().filter_map(row).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each case is a list of boxes of ONE part, each turned about Z and then moved.
    #[test]
    fn the_table_of_both_kernels() {
        let table: Value = serde_json::from_str(include_str!("../../tests/grain_across_cases.json")).unwrap();
        let v3 = |v: &Value| [0, 1, 2].map(|k| v[k].as_f64().unwrap());
        for case in table["cases"].as_array().unwrap() {
            let (mut pos, mut tris) = (Vec::new(), Vec::new());
            for b in case["boxes"].as_array().unwrap() {
                let (size, turn, at) = (v3(&b[0]), b[1].as_f64().unwrap().to_radians(), v3(&b[2]));
                let n = pos.len() as u32;
                for i in 0..8 {
                    let [x, y, z] = [0, 1, 2].map(|k| if i >> k & 1 == 1 { size[k] / 2.0 } else { -size[k] / 2.0 });
                    let (s, c) = turn.sin_cos();
                    pos.push([c * x - s * y + at[0], s * x + c * y + at[1], z + at[2]]);
                }
                for t in table["box"].as_array().unwrap() {
                    tris.push([0, 1, 2].map(|k| n + t[k].as_u64().unwrap() as u32));
                }
            }
            let tex: Vec<[Vec3; 3]> = tris.iter().map(|t: &[u32; 3]| t.map(|i| pos[i as usize])).collect();
            let wood = Wood {
                origin: v3(&case["origin"]),
                trunk: v3(&case["trunk"]),
                label: case["label"].as_str().unwrap().into(),
            };
            let part = case["part"].as_str().unwrap().to_string();
            let found = [(part.clone(), measure(&pos, &tris, &tex, wood.trunk))];
            let rows = advisories(&found, &HashMap::from([(part, wood)]), case["src"].as_str().unwrap());
            let said: Vec<&str> = rows.iter().map(|a| a.msg.as_str()).collect();
            assert_eq!(said, case["says"].as_str().into_iter().collect::<Vec<_>>(), "{}", case["name"]);
        }
    }
}
