//! The parts of an export at `low` or `high` that must take the mesh of `standard`
//! (`agent-plans/2026-12-31-export-quality.md`).
//!
//! A quality changes the number of points on a curve and nothing else. A part takes the mesh of
//! `standard` when the other mesh is open and it was closed, when it falls into another number of
//! pieces, or when a `round` or a `bevel` of it gets another width. Two parts take it when they
//! touch or flicker and did not at `standard`. The report of the export names each one.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use super::{
    aabb, boxes_meet, cross_part_zfight, dist, logical_relations, obj_name, overlap, rest_worlds, world_faces, Shapes,
    Solid, OVERLAP_EPS_FLOOR, OVERLAP_EPS_REL,
};
use crate::ast::Stmt;
use crate::detail::{Detail, Quality};
use crate::ir::AssetIR;
use crate::mat4::Vec3;
use crate::realize::Mesh;

/// The detail of the parts of one export.
#[derive(Clone, Debug, Default)]
pub struct ExportDetail {
    /// `None` is the fixed counts of `standard`, for all parts.
    pub detail: Option<Detail>,
    /// The ids of the parts that take the mesh of `standard`, each with the reason.
    pub plain: BTreeMap<String, String>,
}

impl ExportDetail {
    /// The detail for the part `id`.
    pub fn of(&self, id: &str) -> Option<Detail> {
        self.detail.filter(|_| !self.plain.contains_key(id))
    }
}

/// What a quality must keep of a mesh.
struct Look {
    closed: bool,
    pieces: usize,
    cut: Cut,
}

fn look(mesh: &Mesh, cut: Option<(f64, f64)>) -> Look {
    Look { closed: crate::mass::is_closed(mesh), pieces: pieces(mesh), cut }
}

/// The pieces that the triangles make through the vertices that they share. Two copies in one
/// group that only touch are two pieces, at each quality.
fn pieces(mesh: &Mesh) -> usize {
    fn root(up: &mut [u32], mut i: u32) -> u32 {
        while up[i as usize] != i {
            up[i as usize] = up[up[i as usize] as usize];
            i = up[i as usize];
        }
        i
    }
    let mut up: Vec<u32> = (0..mesh.pos.len() as u32).collect();
    for t in &mesh.tris {
        let [a, b, c] = t.map(|i| root(&mut up, i));
        let least = a.min(b).min(c);
        for i in [a, b, c] {
            up[i as usize] = least;
        }
    }
    let roots: BTreeSet<u32> = mesh.tris.iter().map(|t| root(&mut up, t[0])).collect();
    roots.len()
}

/// The mesh of an export at `low` or `high`, and the narrowest cut of it.
pub fn realize_at<R>(detail: Option<Detail>, make: impl FnOnce() -> R) -> (R, Cut) {
    crate::bevel::take_narrow_cut();
    let made = crate::detail::run(detail, make);
    (made, crate::bevel::take_narrow_cut().map(|c| (c.asked, c.built)))
}

/// The width that the narrowest cut asked for, and the one that it got.
pub type Cut = Option<(f64, f64)>;

/// The reason why a part does not take the mesh `fine`.
fn changed(plain: &Look, fine: &Look) -> Option<String> {
    let mm = |x: f64| format!("{:.3} mm", x * 1e3);
    let width = |l: &Look, other: &Look| l.cut.map(|c| c.1).or(other.cut.map(|c| c.0));
    match (width(plain, fine), width(fine, plain)) {
        (Some(a), Some(b)) if (a - b).abs() > 1e-6 * a.max(b) => {
            return Some(format!("an edge cut of it is {} wide there, and {} wide at `standard`", mm(b), mm(a)))
        }
        _ => {}
    }
    if plain.closed && !fine.closed {
        return Some("its surface is not closed there".into());
    }
    (plain.pieces != fine.pieces)
        .then(|| format!("it has {} pieces there, and {} at `standard`", fine.pieces, plain.pieces))
}

/// A mesh at its place, with the solid that the tests read.
struct Body {
    mesh: Mesh,
    solid: Arc<Solid>,
    diag: f64,
}

impl Body {
    fn new(mesh: Mesh, shapes: &Shapes) -> Body {
        Body { solid: shapes.solid(&mesh), diag: if mesh.pos.is_empty() { 0.0 } else { size(&mesh.pos) }, mesh }
    }
}

/// The pairs of parts that touch or flicker in `now` and not in `old`, of the pairs with a part of
/// `fresh` that are not both as in `old`.
fn new_contacts(
    names: &[String],
    old: &[&Body],
    now: &[&Body],
    differs: &[bool],
    fresh: &[bool],
    apart: &(dyn Fn(usize, usize) -> bool + Sync),
) -> Vec<(usize, usize, &'static str)> {
    let live: Vec<usize> = (0..now.len()).filter(|&i| !now[i].mesh.pos.is_empty()).collect();
    let mut near = BTreeSet::new();
    for (x, &i) in live.iter().enumerate() {
        for &k in &live[x + 1..] {
            if (differs[i] || differs[k]) && (fresh[i] || fresh[k]) && boxes_meet(&now[i].solid, &now[k].solid) {
                near.insert((i, k));
            }
        }
    }
    let crosses = |a: &Solid, b: &Solid| matches!((&a.bvh, &b.bvh), (Some(p), Some(q)) if p.overlaps(a, q, b));
    // a `Mesh` cannot go to another thread
    let solids = |of: &[&Body]| of.iter().map(|b| (b.solid.clone(), b.diag)).collect::<Vec<_>>();
    let (was, is) = (solids(old), solids(now));
    let pairs: Vec<_> = near.iter().copied().collect();
    let hits = super::shapes::map_on_all_cores(&pairs, |&(i, k)| {
        let deep = |of: &[(Arc<Solid>, f64)]| {
            let eps = OVERLAP_EPS_FLOOR.max(OVERLAP_EPS_REL * of[i].1.min(of[k].1));
            overlap(&of[i].0, &of[k].0, eps) > 0.0
        };
        // the surfaces that met before are not a new contact, and most pairs that meet are these
        apart(i, k) && !crosses(&was[i].0, &was[k].0) && deep(&is) && !deep(&was)
    });
    let mut out: Vec<_> = pairs.iter().zip(hits).filter(|h| h.1).map(|(&(i, k), _)| (i, k, "overlap")).collect();

    let asked: Vec<usize> = near.iter().flat_map(|&(i, k)| [i, k]).collect::<BTreeSet<_>>().into_iter().collect();
    let flicker = |of: &[&Body], some: &[usize]| {
        let parts: Vec<_> = some.iter().map(|&i| (names[i].clone(), of[i].mesh.clone())).collect();
        let bare: Vec<_> = parts.iter().map(|(_, m)| (&m.pos, &m.tris)).collect();
        let faces = super::shapes::map_on_all_cores(&bare, |(pos, tris)| world_faces(pos, tris));
        let solids: Vec<_> = some.iter().map(|&i| of[i].solid.clone()).collect();
        let wanted = |a: usize, b: usize| {
            let (a, b) = (some[a], some[b]);
            near.contains(&(a.min(b), a.max(b)))
        };
        let rows = cross_part_zfight(&parts, &faces, &solids, &|_, _, _, _| None, &wanted);
        let at = |n: &String| some.iter().copied().find(|&i| names[i] == *n);
        rows.iter().filter_map(|a| Some((at(&a.parts[0])?, at(&a.parts[1])?))).collect::<Vec<_>>()
    };
    for (a, b) in flicker(now, &asked) {
        let (i, k) = (a.min(b), a.max(b));
        let known = out.iter().any(|h| (h.0, h.1) == (i, k));
        if !known && flicker(old, &[i, k]).is_empty() {
            out.push((i, k, "flicker against each other"));
        }
    }
    out
}

fn size(pos: &[Vec3]) -> f64 {
    let (lo, hi) = aabb(pos);
    dist(lo, hi)
}

/// The parts at `standard`, which an export at another quality compares with.
pub struct Plain {
    pub detail: Detail,
    parts: Vec<Option<(Look, Body)>>,
    store: Shapes,
}

/// Move the mesh of the part `id` to its place in the model at rest.
type Place<'a> = &'a dyn Fn(&str, Mesh) -> Mesh;

fn with_place<R>(ir: &AssetIR, f: impl FnOnce(Place<'_>) -> R) -> R {
    let worlds = rest_worlds(ir);
    f(&|id, mut m| {
        if let Some(w) = worlds.get(id) {
            m.transform(w);
        }
        m
    })
}

impl Plain {
    /// `None` at `standard`, and for a model with no size.
    pub fn of(ir: &AssetIR, quality: Quality) -> Option<Plain> {
        if quality == Quality::Standard {
            return None;
        }
        let _t = crate::timings::span_labelled(crate::timings::Stage::Realize, || "standard".into());
        let store = Shapes::default();
        let geos: Vec<&serde_json::Value> = ir.parts.iter().map(|p| &p.geo).collect();
        store.fill(&geos, false);
        let looks = super::shapes::map_on_all_cores(&geos, |g| {
            let cell = store.get(g, false);
            let made = cell.get()?;
            let mesh = made.mesh()?.ok()??;
            Some((look(&mesh, made.narrow_cut.map(|c| (c.asked, c.built))), mesh.pos, mesh.tris))
        });
        let parts: Vec<_> = with_place(ir, |place| {
            let mut out = Vec::with_capacity(ir.parts.len());
            for (p, made) in ir.parts.iter().zip(looks) {
                out.push(made.map(|(look, pos, tris)| {
                    (look, Body::new(place(&p.id, Mesh { pos, tris, ..Mesh::default() }), &store))
                }));
            }
            out
        });
        let boxes: Vec<Vec3> = parts
            .iter()
            .flatten()
            .filter(|p| !p.1.mesh.pos.is_empty())
            .flat_map(|p| <[Vec3; 2]>::from(aabb(&p.1.mesh.pos)))
            .collect();
        let detail = if boxes.is_empty() { None } else { quality.detail(size(&boxes)) }?;
        Some(Plain { detail, parts, store })
    }

    /// The parts that cannot take the meshes `fine`, one for each part of `ir`, in its own frame.
    /// `sizes` has the parts whose size moves in a clip.
    pub fn compare(
        &self,
        ir: &AssetIR,
        body: &[Stmt],
        fine: &[Option<(&Mesh, Cut)>],
        sizes: &BTreeSet<&str>,
    ) -> ExportDetail {
        let _t = crate::timings::span_labelled(crate::timings::Stage::Realize, || "compare".into());
        let mut out = ExportDetail { detail: Some(self.detail), ..Default::default() };
        for ((p, plain), fine) in ir.parts.iter().zip(&self.parts).zip(fine) {
            let why = match (plain, fine) {
                // one mesh serves each size, and the largest one needs the most points
                _ if sizes.contains(p.id.as_str()) => Some("its size moves in a clip".into()),
                (Some(a), Some((m, cut))) => changed(&a.0, &look(m, *cut)),
                (Some(_), None) => Some("it does not build there".into()),
                (None, _) => None,
            };
            out.plain.extend(why.map(|w| (p.id.clone(), w)));
        }
        let names: Vec<String> = ir.parts.iter().map(|p| obj_name(&p.id)).collect();
        let (_, moves, joined) = logical_relations(ir, body);
        let apart = |i: usize, k: usize| {
            let (a, b) = (&names[i], &names[k]);
            let related = joined.get(a).is_some_and(|c| joined.get(b) == Some(c));
            !related && !moves.contains(a) && !moves.contains(b)
        };
        let at_fine: Vec<Body> = with_place(ir, |place| {
            let bare = |m: &Mesh| Mesh { pos: m.pos.clone(), tris: m.tris.clone(), ..Mesh::default() };
            let at = |(p, m): (&crate::ir::PartNode, &Option<(&Mesh, Cut)>)| {
                Body::new(m.map(|m| place(&p.id, bare(m.0))).unwrap_or_default(), &self.store)
            };
            ir.parts.iter().zip(fine).map(at).collect()
        });
        let none = Body::new(Mesh::default(), &self.store);
        let old: Vec<&Body> = self.parts.iter().map(|p| p.as_ref().map_or(&none, |p| &p.1)).collect();
        // a part that goes back to `standard` is new to its neighbours, so look again
        let mut fresh = vec![true; names.len()];
        for _ in 0..4 {
            let now: Vec<&Body> = ir.parts.iter().enumerate()
                .map(|(i, p)| if out.plain.contains_key(&p.id) { old[i] } else { &at_fine[i] })
                .collect();
            let differs: Vec<bool> = (0..now.len())
                .map(|i| now[i].mesh.pos != old[i].mesh.pos || now[i].mesh.tris != old[i].mesh.tris)
                .collect();
            let hits = new_contacts(&names, &old, &now, &differs, &fresh, &apart);
            fresh = vec![false; names.len()];
            for (i, k, how) in &hits {
                for (me, other) in [(*i, *k), (*k, *i)] {
                    let why = || format!("it and `{}` {how} there", names[other]);
                    if !out.plain.contains_key(&ir.parts[me].id) {
                        out.plain.insert(ir.parts[me].id.clone(), why());
                        fresh[me] = true;
                    }
                }
            }
            if hits.is_empty() {
                break;
            }
        }
        out
    }
}
