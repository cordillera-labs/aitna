//! AF-39: a pose `M` of an instance with a `travel` joint shows the image under `M` of
//! the instance with no pose. The Python twin, with more poses, is
//! `test_travel_instance_pose` (`aitna/bpy/test_eval.py`).

use std::collections::{BTreeMap, HashMap};

use aitna_core::ast::StmtKind;
use aitna_core::ir::AssetIR;
use aitna_core::mat4::Mat4;
use aitna_core::rigmath::{part_worlds, Joint, JointKind};

const RIG: &str = "wagon = shape {
  param t: ratio in 0..1 = 0
  param a: angle in -1.6..1.6 = 0
  part car = cube(0.1)
  part bed = box((-0.5, -0.1, -0.2), (0.5, 0.1, -0.1))
  part arm = box((0, -0.02, 0), (0.3, 0.02, 0.04)) |> move((0.02, 0.05, 0.03))
  part tool = box((0, 0, 0), (0.05, 0.02, 0.03))
  anchor track = catmull([(-0.4, 0, 0), (0, 0.2, 0.1), (0.4, 0, 0.3), (0.5, 0.3, 0.2)])
  anchor seat = planar(normal: (0, 0, 1)) on car
  anchor foot = pivot((0.1, 0, -0.2), about: (0, 0, 1))
  joint ride = travel car to:track -> s = t
  joint swing = hinge arm on ride to:(pivot((0.02, 0.05, 0.03), about: (0, 1, 0))) -> r = a
  attach tool to:(planar(normal: (0, 0, 1)) on arm) at:(0.5, 0.5)
  finish (planar(normal: (0, 0, 1)) on car) with:material(roughness: 0.2)
}
";

const DOFS: &str = "t: 0.3, a: 0.7";

fn compile(top: &str) -> AssetIR {
    let src = format!("{RIG}top = shape {{\n{top}}}\n");
    let prog = aitna_core::parse(&src).expect("the source parses");
    let body = prog
        .iter()
        .find_map(|st| match &st.kind {
            StmtKind::Shape { name, body } if name == "top" => Some(body),
            _ => None,
        })
        .expect("shape top");
    let ir = aitna_core::compile::compile_static("top", body, &src, None, &BTreeMap::new(), &prog)
        .expect("the source compiles");
    assert!(ir.skips.is_empty(), "{:?}", ir.skips);
    ir
}

/// The matrix from the geometry of each part to the world.
fn worlds(ir: &AssetIR) -> HashMap<String, Mat4> {
    let v3 = |v: &[f64]| [v[0], v[1], v[2]];
    let joints: Vec<Joint> = ir
        .joints
        .iter()
        .map(|j| Joint {
            id: j.id.clone(),
            kind: JointKind::from(j.kind.as_str()),
            pivot: v3(&j.pivot),
            axis: v3(&j.axis),
            path_pieces: j.path_pieces.clone(),
            rail_turn: j.rail_turn,
            parent: j.parent.clone(),
            rest: j.rest,
        })
        .collect();
    let owner: HashMap<String, String> = ir
        .parts
        .iter()
        .filter_map(|p| Some((p.id.clone(), p.owner.clone()?)))
        .collect();
    let pw = part_worlds(&joints, &owner, &HashMap::new());
    ir.parts
        .iter()
        .map(|p| {
            let mut m = pw.get(&p.id).cloned().unwrap_or(Mat4::IDENT);
            let mut geo = &p.geo;
            while geo["$"] == "Xf" {
                let e: Vec<f64> = serde_json::from_value(geo["mat"]["m"].clone()).unwrap();
                m = m.matmul(&Mat4::of(e.try_into().unwrap()));
                geo = &geo["child"];
            }
            (p.id.clone(), m)
        })
        .collect()
}

fn off(a: &Mat4, b: &Mat4) -> f64 {
    a.m.iter()
        .zip(&b.m)
        .fold(0.0, |w, (x, y)| w.max((x - y).abs()))
}

fn wagon(pipe: &str) -> String {
    format!(
        "  part w = wagon({DOFS}){pipe}\n  part hat = box((0, 0, 0), (0.05, 0.05, 0.05))\n  \
         attach hat to:w.seat at:(0.5, 0.5)\n"
    )
}

#[test]
fn a_posed_instance_is_the_image_of_the_instance() {
    let still = compile(&wagon(""));
    assert!(still.joints.iter().all(|j| j.rail_turn.is_none()));
    let base = worlds(&still);
    let turn = Mat4::rot('x', 1.2);
    let flip = Mat4::scale([1.0, -1.0, 1.0]);
    let cases = [
        (
            " |> move((0, 2, 0))",
            Mat4::translate([0.0, 2.0, 0.0]),
            false,
        ),
        (" |> rotx(1.2)", turn.clone(), true),
        (" |> scale(2)", Mat4::scale_uniform(2.0), false),
        (
            " |> scale((-1, 1, 1))",
            Mat4::scale([-1.0, 1.0, 1.0]),
            false,
        ),
        (
            " |> rotx(1.2) |> scale((1, -1, 1))",
            flip.matmul(&turn),
            true,
        ),
    ];
    for (pipe, m, turned) in cases {
        let ir = compile(&wagon(pipe));
        let got = worlds(&ir);
        for (id, w) in base.iter().filter(|(id, _)| *id != "hat") {
            let err = off(&m.matmul(w), &got[id]);
            assert!(err < 1e-12, "{pipe}: {id} is off by {err}");
        }
        // the guest on the port of the carriage has no scale, but it has the same place
        let seat = |w: &HashMap<String, Mat4>| {
            w["w::car"]
                .inverse()
                .matmul(&w["hat"])
                .xform_point([0.0; 3])
        };
        let (a, b) = (seat(&base), seat(&got));
        assert!(
            (0..3).all(|i| (a[i] - b[i]).abs() < 1e-12),
            "{pipe}: hat at {b:?} for {a:?}"
        );
        let ride = ir.joints.iter().find(|j| j.id == "w::ride").unwrap();
        assert_eq!(ride.rail_turn.is_some(), turned, "{pipe}");
        let wire = serde_json::to_value(ride).unwrap();
        assert_eq!(
            wire.get("rail_turn").is_some(),
            turned,
            "{pipe}: an absent key, not null"
        );
    }
}

#[test]
fn an_uneven_scale_of_a_rail_that_bends_gets_a_row() {
    for (pipe, want) in [(" |> scale((1, 2, 1))", 1), (" |> scale(2) |> rotx(1)", 0)] {
        let rows = aitna_core::review::rail_scale_advisories(&compile(&wagon(pipe)));
        assert_eq!(rows.len(), want, "{pipe}");
        assert!(rows
            .iter()
            .all(|r| r.code == "W-RAIL-SCALE" && r.parts == ["w__car"]));
    }
}

/// The lines that the message gives compile, and they give no row.
#[test]
fn the_advice_for_an_uneven_rail_works() {
    let rig = |profile: &str, pipe: &str| {
        let bed = format!("  let rail = catmull([(-0.4, 0, 0), (0, 0.2, 0.1), (0.4, 0, 0.3)])\n  part bed = {profile}\n");
        compile(&format!(
            "{bed}  part car = cube(0.1)\n  part w = wagon({DOFS}){pipe}\n"
        ))
    };
    let uneven = rig("sweep(disc(0.02)) along rail", " |> scale((1, 2, 1))");
    let row = &aitna_core::review::rail_scale_advisories(&uneven)[0].msg;
    let lines: Vec<&str> = row.split('`').skip(1).step_by(2).collect();
    assert_eq!(lines.len(), 2, "{row}");
    let good = rig(lines[1], &format!(" {}", lines[0]));
    assert!(aitna_core::review::rail_scale_advisories(&good).is_empty());
}

#[test]
fn each_seated_or_stamped_copy_rides_its_own_rail() {
    let base = worlds(&compile(&format!("  part w = wagon({DOFS})\n")));
    let slab = "  part base = box((-1, -1, 0), (1, 1, 0.5)) |> rotx(0.4)\n";
    let face = "(planar(normal: (0, 0, 1)) on base)";
    let stamped = format!("radial(3) of {{ wagon({DOFS}) |> move((1, 0, 0)) }}");
    for (name, copies, top) in [
        (
            "attach",
            1,
            format!("{slab}  part w = wagon({DOFS})\n  attach w to:{face} at:(0.3, 0.5)\n"),
        ),
        (
            "mirror",
            2,
            format!("  part w = mirror(axis: x) of {{ wagon({DOFS}) |> move((1, 0, 0)) }}\n"),
        ),
        (
            "grid",
            4,
            format!("{slab}  part w = grid(2, 2) on {face} of {{ wagon({DOFS}) }}\n"),
        ),
        (
            "by a port",
            3,
            format!("{slab}  part w = {stamped}\n  attach w by:foot to:{face} at:(0.3, 0.5)\n"),
        ),
    ] {
        let got = worlds(&compile(&top));
        // no joint moves the bed, so the bed gives the pose of its copy
        let beds: Vec<&String> = got.keys().filter(|k| k.ends_with("bed")).collect();
        assert_eq!(beds.len(), copies, "{name}");
        for bed in beds {
            for part in ["car", "arm", "tool"] {
                let id = format!("{}{part}", bed.strip_suffix("bed").unwrap());
                let err = off(&got[bed].matmul(&base[&format!("w::{part}")]), &got[&id]);
                assert!(err < 1e-12, "{name}: {id} is off by {err}");
            }
        }
    }
}

#[test]
fn a_finish_region_on_the_carriage_stays_in_its_frame() {
    let normal = |pipe: &str| {
        let ir = compile(&wagon(pipe));
        let f = ir
            .finishes
            .iter()
            .find(|f| f["target"][1] == "w::car")
            .expect("the finish of the car");
        f["target"][2].clone()
    };
    assert_eq!(normal(" |> rotx(1.2) |> move((0, 2, 0))"), normal(""));
}
