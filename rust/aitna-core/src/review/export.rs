//! The parts of an export at `low` or `high` that must take the mesh of `standard`
//! (`agent-plans/2026-12-31-export-quality.md`).
//!
//! A quality changes the number of points on a curve and nothing else. A part takes the mesh of
//! `standard` when the other mesh is open and it was closed, when it falls into another number of
//! pieces, or when a `round` or a `bevel` of it gets another width. Two parts take it when they
//! press into each other by more than the error of the quality, or flicker, and did not at
//! `standard`. The report of the export names each one.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::{Arc, Mutex, OnceLock};

use super::{
    aabb, boxes_meet, cross_part_zfight, dist, logical_relations, obj_name, overlap, rest_worlds, world_faces, Shapes,
    Solid, OVERLAP_EPS_FLOOR, OVERLAP_EPS_REL,
};
use crate::ast::Stmt;
use crate::detail::{Detail, Level};
use crate::exact2d::PlaneKey;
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

/// What `make` realizes, and the narrowest cut of it.
pub fn with_cut<R>(make: impl FnOnce() -> R) -> (R, Cut) {
    crate::bevel::take_narrow_cut();
    let made = make();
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

fn of_both(old: &[&Body], now: &[&Body], i: usize, corner: impl Fn(&Solid) -> Vec3) -> [Vec3; 2] {
    [corner(&old[i].solid), corner(&now[i].solid)]
}

/// The pairs of parts that touch or flicker in `now` and not in `old`, of the pairs with a part of
/// `fresh` that are not both as in `old`. The quality promises an error up to `allowed`, so an
/// overlap that is not deeper is no contact. Two faces in one plane are, at each depth.
fn new_contacts(
    names: &[String],
    old: &[&Body],
    now: &[&Body],
    differs: &[bool],
    fresh: &[bool],
    apart: &(dyn Fn(usize, usize) -> bool + Sync),
    allowed: f64,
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
    let hits = super::shapes::map_in_one_span(&pairs, |&(i, k)| {
        let deep = |of: &[(Arc<Solid>, f64)]| {
            let eps = OVERLAP_EPS_FLOOR.max(OVERLAP_EPS_REL * of[i].1.min(of[k].1)).max(allowed);
            overlap(&of[i].0, &of[k].0, eps) > 0.0
        };
        // A quality moves a surface by less than a part is thick. So a part that is new inside
        // another one goes through its surface, and the slow test of each point is for these alone.
        // Surfaces that met before are no new contact.
        let new = apart(i, k) && crosses(&is[i].0, &is[k].0) && !crosses(&was[i].0, &was[k].0);
        new && deep(&is) && !deep(&was)
    });
    let mut out: Vec<_> = pairs.iter().zip(hits).filter(|h| h.1).map(|(&(i, k), _)| (i, k, "overlap")).collect();

    let asked: Vec<usize> = near.iter().flat_map(|&(i, k)| [i, k]).collect::<BTreeSet<_>>().into_iter().collect();
    // Two faces that were in one plane before stay there, and their edges move by the error of the
    // quality. The pair flickers when it is in one plane now and was not.
    let mut boxes: BTreeMap<usize, Vec<(Vec3, Vec3)>> = BTreeMap::new();
    for &(i, k) in &pairs {
        for (me, other) in [(i, k), (k, i)] {
            // a plane that two parts share runs through the boxes of both, before and after
            let ([a, b], [c, d]) = (of_both(old, now, other, |s| s.lo), of_both(old, now, other, |s| s.hi));
            let low = std::array::from_fn(|x| a[x].min(b[x]) - allowed);
            boxes.entry(me).or_default().push((low, std::array::from_fn(|x| c[x].max(d[x]) + allowed)));
        }
    }
    let faces = |of: &[&Body]| {
        let near = |i: &usize| {
            let (pos, near) = (&of[*i].mesh.pos, &boxes[i]);
            let meets = |t: &&[u32; 3]| {
                let [a, b, c] = t.map(|v| pos[v as usize]);
                near.iter().any(|(lo, hi)| {
                    (0..3).all(|x| a[x].min(b[x]).min(c[x]) <= hi[x] && a[x].max(b[x]).max(c[x]) >= lo[x])
                })
            };
            (&pos[..], of[*i].mesh.tris.iter().filter(meets).copied().collect())
        };
        let bare: Vec<(&[Vec3], Vec<[u32; 3]>)> = asked.iter().map(near).collect();
        let some: Vec<_> = bare.iter().map(|b| b.0).zip(super::shared_faces(&bare)).collect();
        super::shapes::map_in_one_span(&some, |(pos, tris)| world_faces(pos, tris))
    };
    let planes = |of: &[&Body]| -> Vec<BTreeSet<PlaneKey>> {
        faces(of).into_iter().map(|f| f.into_iter().map(|f| f.key).collect()).collect()
    };
    let before = std::cell::OnceCell::new();
    let parts: Vec<_> = asked.iter().map(|&i| (names[i].clone(), now[i].mesh.clone())).collect();
    let held: Vec<_> = asked.iter().map(|&i| now[i].solid.clone()).collect();
    let wanted = |a: usize, b: usize, plane: &PlaneKey| {
        let (i, k) = (asked[a], asked[b]);
        near.contains(&(i.min(k), i.max(k))) && {
            // few models have a plane that two near parts share, and the others skip this
            let before = before.get_or_init(|| planes(old));
            !(before[a].contains(plane) && before[b].contains(plane))
        }
    };
    let at = |n: &String| asked.iter().copied().find(|&i| names[i] == *n);
    for row in cross_part_zfight(&parts, &faces(now), &held, &|_, _, _, _| None, &wanted) {
        let (Some(a), Some(b)) = (at(&row.parts[0]), at(&row.parts[1])) else { continue };
        let (i, k) = (a.min(b), a.max(b));
        if !out.iter().any(|h| (h.0, h.1) == (i, k)) {
            out.push((i, k, "flicker against each other"));
        }
    }
    out
}

fn size(pos: &[Vec3]) -> f64 {
    let (lo, hi) = aabb(pos);
    dist(lo, hi)
}

/// What the comparison needs of a shape. A `Mesh` holds exact texture maps, which cannot go to
/// another thread.
struct Shape {
    mesh: Result<Option<Bare>, String>,
    cut: Cut,
}

/// The points and the triangles of a mesh, and whether it is the output of the CSG kernel.
type Bare = (Vec<Vec3>, Vec<[u32; 3]>, bool);

impl Shape {
    fn of((made, cut): (crate::realize::Realized, Cut)) -> Shape {
        let bare = |m: Mesh| {
            let kernel = m.is_kernel_output();
            (m.pos, m.tris, kernel)
        };
        Shape { mesh: made.map(|m| m.map(bare)), cut }
    }

    fn mesh(&self) -> crate::realize::Realized {
        let whole = |(pos, tris, kernel): Bare| {
            let mut m = Mesh { pos, tris, ..Mesh::default() };
            if kernel {
                // the place of the shape then rounds as it does in the export
                m.mark_kernel_output();
            }
            m
        };
        self.mesh.clone().map(|m| m.map(whole))
    }
}

/// The parts at `standard`, which an export at another quality compares with.
pub struct Plain {
    pub detail: Detail,
    parts: Vec<Option<(Look, Body)>>,
    store: Shapes,
}

/// How a part looks, with its points and its triangles.
type Local = (Look, Vec<Vec3>, Vec<[u32; 3]>);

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
    pub fn of(ir: &AssetIR, quality: Level) -> Option<Plain> {
        if quality == Level::Standard {
            return None;
        }
        let _t = crate::timings::span_labelled(crate::timings::Stage::Realize, || "standard".into());
        let store = Shapes::default();
        let geos: Vec<_> = ir.parts.iter().map(|p| (&p.geo, &p.curves)).collect();
        let known = Mutex::new(HashMap::<Vec<u8>, Arc<OnceLock<Shape>>>::new());
        let looks = super::shapes::map_in_one_span(&geos, |(geo, curves)| {
            let mut cut = None;
            let made = crate::realize::realize_part_in(geo, curves, &mut |key, make| {
                let cell = known.lock().unwrap().entry(key()).or_default().clone();
                // a second thread that wants the shape waits here for the first one
                let shape = cell.get_or_init(|| Shape::of(with_cut(make)));
                cut = shape.cut;
                shape.mesh()
            });
            let mesh = made.ok()??.mesh;
            Some((look(&mesh, cut), mesh.pos, mesh.tris))
        });
        Plain::placed(ir, quality, looks, store)
    }

    /// [`Plain::of`] from the parts at `standard` that the caller has, one for each part of `ir`, in
    /// its own frame.
    pub fn of_meshes(ir: &AssetIR, quality: Level, made: &[Option<(&Mesh, Cut)>]) -> Option<Plain> {
        let bare = |(m, cut): (&Mesh, Cut)| (look(m, cut), m.pos.clone(), m.tris.clone());
        let looks = made.iter().map(|m| m.map(bare)).collect();
        Plain::placed(ir, quality, looks, Shapes::default())
    }

    fn placed(ir: &AssetIR, quality: Level, looks: Vec<Option<Local>>, store: Shapes) -> Option<Plain> {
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
            let hits = new_contacts(&names, &old, &now, &differs, &fresh, &apart, self.detail.eps);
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

#[cfg(test)]
mod tests {
    use super::*;

    fn cube(lo: Vec3, side: f64) -> Mesh {
        let at = |i: usize| std::array::from_fn(|k| lo[k] + if i >> k & 1 == 1 { side } else { 0.0 });
        let tris = vec![
            [0, 2, 1], [1, 2, 3], [4, 5, 6], [5, 7, 6], [0, 1, 4], [1, 5, 4],
            [2, 6, 3], [3, 6, 7], [0, 4, 2], [2, 4, 6], [1, 3, 5], [3, 7, 5],
        ];
        Mesh { pos: (0..8).map(at).collect(), tris, ..Mesh::default() }
    }

    /// The contacts when a cube goes from a gap to `depth` in a larger one. The quality has an error
    /// of 1 mm.
    fn contacts(depth: f64) -> Vec<(usize, usize, &'static str)> {
        let store = Shapes::default();
        let body = |m: Mesh| Body::new(m, &store);
        let (still, far) = (body(cube([-1.0, 0.0, 0.0], 1.0)), body(cube([0.01, 0.3, 0.3], 0.1)));
        let near = body(cube([-depth, 0.3, 0.3], 0.1));
        let names = ["still".to_string(), "moved".to_string()];
        new_contacts(&names, &[&still, &far], &[&still, &near], &[false, true], &[false, true], &|_, _| true, 1e-3)
    }

    #[test]
    fn a_new_contact_counts_when_it_is_deeper_than_the_error() {
        assert_eq!(contacts(0.004), [(0, 1, "overlap")]);
        assert_eq!(contacts(0.0005), []);
        assert_eq!(contacts(-0.002), []);
    }
}
