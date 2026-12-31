//! The mass properties of a solid, from its closed mesh: the volume, the centre of mass and the
//! inertia about it (DECISIONS, "A finish fills a solid and covers a face").
//!
//! Each triangle makes a tetrahedron with the point `o`. The signed sum over the triangles is
//! the integral over the solid, so the result is exact for the mesh. `o` is a vertex of the
//! mesh: a part far from the origin then loses no digits.

use crate::mat4::Vec3;
use crate::realize::Mesh;

/// The integrals of a solid with the density 1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Solid {
    /// m³
    pub volume: f64,
    pub centre: Vec3,
    /// About `centre`, in the axes of the mesh: `xx, yy, zz, xy, yz, zx`, in m⁵. An off-diagonal
    /// term is the entry of the tensor, `-∫ x·y`.
    pub inertia: [f64; 6],
}

impl Solid {
    /// The solid with the density `rho`, in kg/m³.
    pub fn body(&self, rho: f64) -> Body {
        Body { mass: rho * self.volume, volume: self.volume, centre: self.centre, inertia: self.inertia.map(|x| rho * x), twice: Some(0.0) }
    }
}

/// Why a mesh has no volume.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoVolume {
    Empty,
    /// An edge does not have one triangle on each side: the mesh is a surface.
    Open,
}

/// Is each directed edge of the mesh met by its reverse, the same number of times? The corners
/// are compared by place: a mesh can hold one point twice.
pub(crate) fn is_closed(m: &Mesh) -> bool {
    let mut count = std::collections::HashMap::<([u64; 3], [u64; 3]), i64>::new();
    let key = |i: u32| m.pos[i as usize].map(|x| (x + 0.0).to_bits());
    for t in &m.tris {
        for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
            let (a, b) = (key(a), key(b));
            match a.cmp(&b) {
                std::cmp::Ordering::Less => *count.entry((a, b)).or_default() += 1,
                std::cmp::Ordering::Greater => *count.entry((b, a)).or_default() -= 1,
                std::cmp::Ordering::Equal => {}
            }
        }
    }
    count.values().all(|n| *n == 0)
}

/// The volume, the centre of mass and the inertia of the solid that `m` encloses.
pub fn solid(m: &Mesh) -> Result<Solid, NoVolume> {
    let Some(first) = m.tris.first() else { return Err(NoVolume::Empty) };
    if !is_closed(m) {
        return Err(NoVolume::Open);
    }
    let o = m.pos[first[0] as usize];
    // ∫1, ∫x, ∫x² and ∫xy over the tetrahedra, from the point `o`
    let (mut v, mut first_moment, mut square, mut cross) = (0.0, [0.0; 3], [0.0; 3], [0.0; 3]);
    for t in &m.tris {
        let p: [Vec3; 3] = t.map(|i| {
            let q = m.pos[i as usize];
            std::array::from_fn(|k| q[k] - o[k])
        });
        let [a, b, c] = p;
        let det = a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0])
            + a[2] * (b[0] * c[1] - b[1] * c[0]);
        v += det / 6.0;
        let sum: Vec3 = std::array::from_fn(|k| a[k] + b[k] + c[k]);
        // ∫ x_i x_j over the tetrahedron (0, a, b, c) is det/120 · (Σ p_i p_j + s_i s_j)
        let both = |i: usize, j: usize| det / 120.0 * (p.iter().map(|q| q[i] * q[j]).sum::<f64>() + sum[i] * sum[j]);
        for k in 0..3 {
            first_moment[k] += det / 24.0 * sum[k];
            square[k] += both(k, k);
            cross[k] += both(k, (k + 1) % 3);
        }
    }
    if v == 0.0 {
        return Err(NoVolume::Empty);
    }
    // a mesh with its faces turned inward gives each integral the other sign
    let s = v.signum();
    let (v, first_moment, square, cross) = (v * s, first_moment.map(|x| x * s), square.map(|x| x * s), cross.map(|x| x * s));
    let d = first_moment.map(|x| x / v);
    let sq: Vec3 = std::array::from_fn(|k| square[k] - v * d[k] * d[k]);
    let cr: Vec3 = std::array::from_fn(|k| cross[k] - v * d[k] * d[(k + 1) % 3]);
    Ok(Solid {
        volume: v,
        centre: std::array::from_fn(|k| o[k] + d[k]),
        inertia: [sq[1] + sq[2], sq[2] + sq[0], sq[0] + sq[1], -cr[0], -cr[1], -cr[2]],
    })
}

/// The mass properties of a part, in the frame of its mesh.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Body {
    /// kg
    pub mass: f64,
    /// m³
    pub volume: f64,
    /// The centre of mass.
    pub centre: Vec3,
    /// About `centre`, in kg·m²: `xx, yy, zz, xy, yz, zx`, the entries of the tensor.
    pub inertia: [f64; 6],
    /// The volume in m³ that `mass` counts twice, because copies in the mesh overlap. `None`:
    /// not checked.
    pub twice: Option<f64>,
}

/// Why a part has no mass.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoMass {
    /// The material that fills it has no `density:`.
    NoDensity,
    NoVolume(NoVolume),
}

/// One rigid body of several: the masses add up, and each inertia moves to the new centre
/// (the parallel-axis theorem). None for an empty list.
pub fn together(bodies: &[Body]) -> Option<Body> {
    let mass: f64 = bodies.iter().map(|b| b.mass).sum();
    if bodies.is_empty() || mass <= 0.0 {
        return None;
    }
    let centre: Vec3 = std::array::from_fn(|k| bodies.iter().map(|b| b.mass * b.centre[k]).sum::<f64>() / mass);
    let mut inertia = [0.0; 6];
    for b in bodies {
        let d: Vec3 = std::array::from_fn(|k| b.centre[k] - centre[k]);
        for k in 0..3 {
            let (i, j) = ((k + 1) % 3, (k + 2) % 3);
            inertia[k] += b.inertia[k] + b.mass * (d[i] * d[i] + d[j] * d[j]);
            inertia[3 + k] += b.inertia[3 + k] - b.mass * d[k] * d[i];
        }
    }
    let twice = bodies.iter().map(|b| b.twice).sum();
    Some(Body { mass, volume: bodies.iter().map(|b| b.volume).sum(), centre, inertia, twice })
}

/// The body of a part: its mesh, filled with materials of these densities
/// ([`crate::finish::PartMaterials::density`]). With more than one, copy `i` of the array takes
/// entry `i % len`.
pub fn body(m: &Mesh, density: &[Option<f64>]) -> Result<Body, NoMass> {
    let of = |m: &Mesh, rho: f64| {
        Ok(solid(m).map_err(NoMass::NoVolume)?.body(rho))
    };
    let known: Vec<f64> = density.iter().map(|d| d.ok_or(NoMass::NoDensity)).collect::<Result<_, _>>()?;
    let out = match known[..] {
        [] => Err(NoMass::NoDensity),
        [rho] => of(m, rho),
        _ => {
            let copies = m.copy_of_triangles().ok_or(NoMass::NoVolume(NoVolume::Open))?;
            let bodies: Vec<Body> = known
                .iter()
                .enumerate()
                .filter_map(|(k, rho)| {
                    let mine = |c: &u32| *c as usize % known.len() == k;
                    let tris: Vec<[u32; 3]> = m.tris.iter().zip(&copies).filter(|(_, c)| mine(c)).map(|(t, _)| *t).collect();
                    (!tris.is_empty()).then(|| of(&Mesh { pos: m.pos.clone(), tris, ..Mesh::default() }, *rho))
                })
                .collect::<Result<_, _>>()?;
            together(&bodies).ok_or(NoMass::NoVolume(NoVolume::Empty))
        }
    };
    out.map(|b| Body { twice: crate::csg::counted_twice(m), ..b })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The mesh of the one part of `part a = <expr>`.
    fn mesh(expr: &str) -> Mesh {
        let src = format!("s = shape {{\n  part a = {expr}\n}}\n");
        let prog = crate::parse(&src).expect(expr);
        let crate::ast::StmtKind::Shape { name, body } = &prog[0].kind else { panic!() };
        let ir = crate::compile::compile_static(name, body, &src, None, &Default::default(), &prog).expect(expr);
        crate::realize::realize_value(&ir.parts[0].geo).expect(expr).expect("a mesh")
    }

    fn near(got: f64, want: f64, rel: f64, what: &str) {
        assert!((got - want).abs() <= rel * want.abs().max(1e-3), "{what}: {got} is not {want}");
    }

    #[test]
    fn a_box_has_the_closed_form_and_the_place_does_not_matter() {
        for at in [[0.0; 3], [3.0, -2.0, 1.0], [1000.0, 2000.0, -500.0]] {
            let s = solid(&mesh(&format!("cube((2, 3, 4)) |> move(({}, {}, {}))", at[0], at[1], at[2]))).unwrap();
            near(s.volume, 24.0, 1e-9, "volume");
            for (got, want) in s.centre.into_iter().zip(at) {
                near(got, want, 1e-9, "centre");
            }
            for (got, want) in s.inertia.iter().zip([50.0, 40.0, 26.0, 0.0, 0.0, 0.0]) {
                assert!((got - want).abs() < 1e-6, "{:?} at {at:?}", s.inertia);
            }
        }
    }

    #[test]
    fn a_turned_box_has_the_turned_tensor() {
        let s = solid(&mesh("cube((2, 3, 4)) |> rotz(0.7)")).unwrap();
        let (sin, cos) = 0.7f64.sin_cos();
        near(s.inertia[0], 50.0 * cos * cos + 40.0 * sin * sin, 1e-6, "xx");
        near(s.inertia[1], 50.0 * sin * sin + 40.0 * cos * cos, 1e-6, "yy");
        near(s.inertia[2], 26.0, 1e-6, "zz");
        near(s.inertia[3], (50.0 - 40.0) * sin * cos, 1e-6, "xy");
    }

    /// A round solid has the mass of its mesh, which is a little less than that of the curve.
    #[test]
    fn a_cylinder_and_a_sphere_come_near_their_closed_forms() {
        use std::f64::consts::PI;
        let s = solid(&mesh("cyl(0.5, 2)")).unwrap();
        let v = PI * 0.25 * 2.0;
        near(s.volume, v, 0.01, "cylinder");
        near(s.inertia[2], v * 0.125, 0.02, "cylinder zz");
        near(s.inertia[0], v * (3.0 * 0.25 + 4.0) / 12.0, 0.02, "cylinder xx");
        let s = solid(&mesh("sphere(1)")).unwrap();
        let v = 4.0 / 3.0 * PI;
        near(s.volume, v, 0.02, "sphere");
        near(s.inertia[0], v * 0.4, 0.03, "sphere xx");
        assert!(s.volume < v);
    }

    #[test]
    fn a_hole_takes_its_mass_away_and_the_sum_of_two_halves_is_the_whole() {
        let s = solid(&mesh("cube(2) ∖ cube(1)")).unwrap();
        near(s.volume, 7.0, 1e-9, "hollow");
        near(s.inertia[0], (8.0 * 4.0 - 1.0) / 6.0, 1e-9, "hollow xx");
    }

    #[test]
    fn a_surface_has_no_volume() {
        assert_eq!(solid(&mesh("disc(1)")), Err(NoVolume::Open));
        assert_eq!(solid(&Mesh::default()), Err(NoVolume::Empty));
    }

    #[test]
    fn two_halves_together_are_the_whole() {
        let half = |x: f64| body(&mesh(&format!("cube((1, 3, 4)) |> move(({x}, 0, 0))")), &[Some(100.0)]).unwrap();
        let whole = body(&mesh("cube((2, 3, 4))"), &[Some(100.0)]).unwrap();
        let sum = together(&[half(-0.5), half(0.5)]).unwrap();
        near(sum.mass, whole.mass, 1e-9, "mass");
        for (a, b) in sum.inertia.iter().zip(whole.inertia).chain(sum.centre.iter().zip(whole.centre)) {
            assert!((a - b).abs() < 1e-6, "{sum:?} is not {whole:?}");
        }
        assert_eq!(body(&mesh("cube(1)"), &[None]), Err(NoMass::NoDensity));
    }

    /// A list of materials on an array: each copy has the weight of its own entry.
    #[test]
    fn each_copy_of_an_array_has_the_weight_of_its_material() {
        let row = mesh("linear(count: 3, offset: (2, 0, 0)) of { cube(1) }");
        let b = body(&row, &[Some(100.0), Some(10.0)]).unwrap();
        near(b.mass, 210.0, 1e-9, "mass");
        near(b.centre[0], (100.0 * 0.0 + 10.0 * 2.0 + 100.0 * 4.0) / 210.0, 1e-9, "centre");
    }

    #[test]
    fn copies_that_overlap_say_so() {
        let twice = |e: &str| body(&mesh(e), &[Some(1.0)]).unwrap().twice.unwrap();
        near(twice("linear(count: 3, offset: (0.75, 0, 0)) of { cube(1) }"), 0.5, 1e-6, "a row of cubes");
        // cubes that touch, a cube in a cavity, and boxes that cross where the solids do not
        for apart in [
            "linear(count: 3, offset: (1, 0, 0)) of { cube(1) }",
            "group([cube(3) ∖ cube(2), cube(1)])",
            "group([sphere(1), sphere(0.5) |> move((1.2, 1.2, 0))])",
        ] {
            assert_eq!(twice(apart), 0.0, "{apart}");
        }
        near(twice("group([cube(2), cube(1)])"), 1.0, 1e-6, "a cube in a cube");
    }

    /// A mirror turns the winding round. The mass stays positive, and the tensor is mirrored.
    #[test]
    fn a_mirrored_part_has_the_same_weight() {
        let wedge = "(cube((2, 1, 1)) ∖ (cube(2) |> move((1, 1, 0.5))))";
        let of = |e: &str| body(&mesh(e), &[Some(100.0)]).unwrap();
        let (a, b) = (of(wedge), of(&format!("{wedge} |> scale((-1, 1, 1))")));
        assert!(a.mass > 0.0 && (a.mass - b.mass).abs() < 1e-6, "{a:?} {b:?}");
        near(b.centre[0], -a.centre[0], 1e-6, "centre");
        for (k, sign) in [1.0, 1.0, 1.0, -1.0, 1.0, -1.0].into_iter().enumerate() {
            assert!((b.inertia[k] - sign * a.inertia[k]).abs() < 1e-5, "{k}: {a:?} {b:?}");
        }
        assert!(a.inertia[3].abs() > 0.1, "the wedge has a product of inertia: {a:?}");
    }
}
