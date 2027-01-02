//! `aitna export glb --decals layers` on each form of host: the faces of a layer, and the picture
//! that a viewer shows on them.

use std::collections::BTreeMap;

use aitna_core::ast::StmtKind;
use aitna_core::compile::compile_static;
use aitna_core::decal::layer::Layer;
use aitna_core::finish::{apply_finishes, PartIn};
use aitna_core::mesh::Mesh;

type P3 = [f64; 3];

/// The mesh of the part `p`, and the layers of its decals.
fn lift(solid: &str, face: &str, marks: &str, material: &str) -> (Mesh, Vec<Layer>) {
    let src = format!(
        "a = shape {{\n  part p = {solid}\n  surface s = {face} on p\n  surface m = {marks}\n  \
         finish p with: material(base_colour: (0.5, 0.5, 0.5))\n  finish m with: material({material})\n}}"
    );
    let prog = aitna_core::parse(&src).expect("the source parses");
    let StmtKind::Shape { name, body, .. } = &prog[0].kind else { panic!("a shape") };
    let ir = compile_static(name, body, &src, None, &BTreeMap::new(), &prog).unwrap();
    let mesh = aitna_core::realize::realize_value(&ir.parts[0].geo).unwrap().expect("a mesh");
    let part = PartIn { name: "p", geo: &ir.parts[0].geo, mesh: &mesh };
    let mut mats = apply_finishes(&[part], &ir.finishes, None).remove(0);
    assert!(mats.error.is_none(), "{:?}", mats.error);
    let layers = mats.lift_decals();
    assert!(mats.slots.iter().all(|s| s.decal.is_empty() && s.clear.is_empty()));
    (mesh, layers)
}

fn mix(mesh: &Mesh, tri: usize, w: P3) -> P3 {
    let p = mesh.tris[tri].map(|v| mesh.pos[v as usize]);
    [0, 1, 2].map(|c| (0..3).map(|k| w[k] * p[k][c]).sum())
}

/// The normal of a triangle, as long as two times its area.
fn across([a, b, c]: [P3; 3]) -> P3 {
    let (u, v) = ([0, 1, 2].map(|k| b[k] - a[k]), [0, 1, 2].map(|k| c[k] - a[k]));
    [0, 1, 2].map(|k| u[(k + 1) % 3] * v[(k + 2) % 3] - u[(k + 2) % 3] * v[(k + 1) % 3])
}

fn dot(a: P3, b: P3) -> f64 {
    (0..3).map(|k| a[k] * b[k]).sum()
}

const HOSTS: [(&str, &str); 6] = [
    ("cube(0.4)", "planar(normal: (0, 1, 0))"),
    ("cyl(0.2, 0.4)", "cylindrical(axis: (0, 0, 1))"),
    ("cone(0.2, 0.4)", "conical(axis: (0, 0, 1))"),
    ("sphere(0.2) |> move((0, 0.6, 0))", "spherical"),
    ("sweep(disc(0.06)) along arc((0, 0, 0), 0.3, 0, 1.6) |> rotx(90°) |> move((1.2, 0, 0))", "tubular"),
    ("sweep(quad(0.12, 0.08) |> round(0.004)) along arc((0, 0, 0), 0.3, 0, 1.4) |> rotx(90°)", "tubular"),
];

/// A mark has its own size on each host, and a pattern of the host is at its true place on it.
#[test]
fn a_layer_shows_the_picture_at_its_place_on_each_host() {
    let framed = "base_colour: (1, 0, 0), alpha: smoothstep(pattern(noise, pitch: 0.05, frame: \
                  frame(normal: (0, 0, 1))), 0.4, 0.6)";
    for (solid, face) in HOSTS {
        let marks = "linear(count: 3, spread: 20%..70%) on s of { quad(0.06, 0.03) |> rotz(20°) }";
        let (mesh, layers) = lift(solid, face, marks, framed);
        assert_eq!(layers.len(), 1, "{solid}");
        let l = &layers[0];
        assert!(l.decal.is_framed() && l.is_cut(), "{solid}");
        let faces = l.faces(&mesh);
        let whole: f64 = faces.iter().map(|f| across(f.at.map(|w| mix(&mesh, f.tri, w)))).map(|n| 0.5 * dot(n, n).sqrt()).sum();
        assert!((whole / (3.0 * 0.06 * 0.03) - 1.0).abs() < 0.03, "{solid}: {whole}");

        // a picture that holds the place of each texel shows each point of a face its own place
        let (w, h) = (512u32, 512u32);
        let picture = l.texels((w, h), |p| (p.below().0, 1.0));
        let mut far = 0.0f64;
        for f in &faces {
            let mid = |v: [(f64, f64); 3]| (v.iter().map(|q| q.0).sum::<f64>() / 3.0, v.iter().map(|q| q.1).sum::<f64>() / 3.0);
            let at = mix(&mesh, f.tri, [0, 1, 2].map(|k| (0..3).map(|c| f.at[c][k]).sum::<f64>() / 3.0));
            let (u, v) = mid(f.uv);
            let texel = (v * f64::from(h)) as usize * w as usize + (u * f64::from(w)) as usize;
            let seen = picture.values[texel];
            // a facet is a chord, so it lies below the surface: measure along it
            let n = across(mesh.tris[f.tri].map(|v| mesh.pos[v as usize]));
            let off = [0, 1, 2].map(|k| seen[k] - at[k]);
            far = far.max((dot(off, off) - dot(off, n).powi(2) / dot(n, n)).max(0.0).sqrt());
        }
        assert!(far < 5e-4, "{solid}: {far}");
    }
}

/// Two marks that touch on a curved host lie one above the other.
#[test]
fn a_mark_on_a_mark_is_higher_on_each_host() {
    for (solid, face) in HOSTS {
        let marks = "disc(0.02) on s @ (40%, 50%)\n  surface n = quad(0.05, 0.05) on s @ (41%, 50%)\n  \
                     finish n with: material(base_colour: (0, 0, 1))";
        let (mesh, layers) = lift(solid, face, marks, "base_colour: (1, 0, 0)");
        let mut levels: Vec<u32> = layers.iter().flat_map(|l| l.faces(&mesh)).map(|f| f.level).collect();
        levels.sort();
        levels.dedup();
        assert_eq!((layers.len(), levels), (2, vec![1, 2]), "{solid}");
    }
}
