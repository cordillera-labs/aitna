//! A REGION port across an instance boundary — the numeric differential.
//!
//! A region port (`anchor pad = planar … on body`, wire 2.2) carries a live
//! `Surface`. It rides an instance pose as a surface: the pose wraps the value in
//! one more `Xf`, and the consumer charts the whole stack ONCE
//! (`chart::surface_chart` peels it into one accumulated matrix and applies one
//! `Chart::transformed`). So the port's centre frame obeys the SURFACE transport
//! laws — the normal is a covector, `t̂_u` a vector, and `t̂_v` is RE-DERIVED as
//! `n̂ × t̂_u`, which keeps the basis right-handed under a REFLECTION.
//!
//! That last clause is what this file exists for. The port record used to measure
//! the face at the boundary and transport the measurement by the FRAME law
//! (unnormalized, `up` as a vector, `right = up × n`). The two laws agree only for
//! a conformal non-reflecting pose, and `mirror` is a real construct — see the
//! `mirror` row below, where the frame law would give `t̂_v = +ẑ` and the surface
//! law gives `−ẑ`.
//!
//! EVERY literal below was MINTED FROM THE REFERENCE (`aitna.bpy.chart` +
//! `aitna.bpy.evaluator`) and is compared by BITS. The same numbers are pinned in
//! `aitna/bpy/test_eval.py::test_region_port_transport_across_instance`, so one
//! divergence reddens both suites.

use aitna_core::ast::StmtKind;
use aitna_core::chart;
use aitna_core::compile::compile_static;
use aitna_core::eval::Env;

/// `(name, pipe, origin, n̂, t̂_u, t̂_v, E_u, E_v, seat translation)`
type Row = (
    &'static str,
    &'static str,
    [f64; 3],
    [f64; 3],
    [f64; 3],
    [f64; 3],
    f64,
    f64,
    [f64; 3],
);

// `E_u` is the wall's circumference, `2πR` at `R = 0.5` — so it EQUALS π by
// arithmetic, not by approximation. The literal is minted from the reference like
// every other number here; spelling it `std::f64::consts::PI` would hide that, and
// the `stacked` row's `3.1415926535897927` (one ULP down, from composing two poses)
// shows why the difference matters.
#[allow(clippy::approx_constant)]
const ROWS: &[Row] = &[
    (
        "translate",
        "|> move((0.3, 0.1, 0.2))",
        [0.8, 0.1, 0.2],
        [1.0, 0.0, 0.0],
        [0.0, 1.0, 0.0],
        [0.0, 0.0, 1.0],
        3.141592653589793,
        2.0,
        [0.8098979485566357, 0.1, 0.2],
    ),
    (
        "rotate",
        "|> rotz(0.7)",
        [0.38242109364224425, 0.3221088436188455, 0.0],
        [0.7648421872844885, 0.644217687237691, 0.0],
        [-0.644217687237691, 0.7648421872844885, 0.0],
        [0.0, -0.0, 1.0],
        3.141592653589793,
        2.0,
        [0.3899914622659308, 0.32848527714639897, 0.0],
    ),
    (
        "mirror",
        "|> scale((-1.0, 1.0, 1.0))",
        [-0.5, 0.0, 0.0],
        [-1.0, -0.0, -0.0],
        [0.0, 1.0, 0.0],
        [0.0, 0.0, -1.0],
        3.141592653589793,
        2.0,
        [-0.5098979485566356, 0.0, 0.0],
    ),
    (
        "stacked",
        "|> rotz(0.7) |> move((0.3, 0.1, 0.2))",
        [0.6824210936422442, 0.4221088436188455, 0.2],
        [0.7648421872844885, 0.644217687237691, 0.0],
        [-0.644217687237691, 0.7648421872844885, 0.0],
        [0.0, -0.0, 1.0],
        3.1415926535897927,
        1.9999999999999998,
        [0.6899914622659307, 0.42848527714639895, 0.2],
    ),
];

/// The posed region VALUE, charted: the same `Xf`-wrapped surface the port record
/// holds after `pose_anchor_geom`, spelled as a pipe so the test builds it through
/// the evaluator rather than by hand.
const CHART_SRC: &str = "
probe = shape {
  part drum = cyl(0.5, 2.0)
  let wall: Surface = (cylindrical on drum) PIPE
}
";

/// The end-to-end seat: a region port reached across an instance as a `to:` target,
/// sampled `at:(0.5, 0.5)`, with a FLAT `by:` face — so the tier-1 cylinder inset is
/// nonzero (opsem §5, "Seat inset").
const SEAT_SRC: &str = "
drumshape = shape {
  part drum = cyl(0.5, 2.0)
  anchor wall = cylindrical on drum
}
asm = shape {
  part b = drumshape() PIPE
  part pad = box((-0.1, -0.2, -0.02), (0.1, 0.2, 0.02))
  attach pad to:b.wall at:(0.5, 0.5) by:(planar(normal: (0, 0, -1)) on pad)
}
";

/// The stamping family's `by:` seat and its inset, on a CURVED host — build steps
/// 3+4 and 5 on the stamping path. `grid(… by: sole) on (cylindrical on barrel)`
/// seats each copy by the named region port and sinks it by the cylinder sagitta.
const STAMP_SRC: &str = "
plate = shape {
  part body = box((-0.1, -0.2, -0.02), (0.1, 0.2, 0.02))
  anchor sole = planar(normal: (0, 0, -1)) on body
}
asm = shape {
  part barrel = cyl(0.5, 2.0)
  part pads = grid(rows: 1, cols: 2, gap: 0.4, by: sole) on (cylindrical on barrel) of { plate() }
}
";

/// MINTED FROM THE REFERENCE (`E.eval_shape` on `STAMP_SRC`).
const STAMP_SEATS: &[(&str, [f64; 3])] = &[
    (
        "pads::0__body",
        [0.4696471113376067, -0.19856361387350663, 0.0],
    ),
    (
        "pads::1__body",
        [0.4696471113376067, 0.19856361387350663, 0.0],
    ),
];

fn bits(name: &str, what: &str, got: f64, want: f64) {
    assert!(
        got.to_bits() == want.to_bits(),
        "{name}/{what}: got {got:?} want {want:?}"
    );
}

fn bits3(name: &str, what: &str, got: [f64; 3], want: [f64; 3]) {
    for i in 0..3 {
        bits(name, &format!("{what}[{i}]"), got[i], want[i]);
    }
}

#[test]
fn a_posed_region_port_charts_by_the_surface_laws() {
    for (name, pipe, o, n, tu, tv, e_u, e_v, _seat) in ROWS {
        let src = CHART_SRC.replace("PIPE", pipe);
        let prog = aitna_core::parse(&src).expect("parse the chart probe");
        let body = prog
            .iter()
            .find_map(|s| match &s.kind {
                StmtKind::Shape { body, .. } => Some(body),
                _ => None,
            })
            .expect("the probe shape");
        let mut env = Env::from_body(body);
        let expr = body
            .iter()
            .find_map(|s| match &s.kind {
                StmtKind::Let { value, .. } => Some(value),
                _ => None,
            })
            .expect("the `wall` binding");
        let g = env.eval(expr).and_then(|v| v.geo()).expect("eval the wall");
        let ch = chart::surface_chart(&g);
        assert!(ch.charted, "{name}: the posed wall must chart");
        let (go, gn, gtu, gtv) = ch.sample(0.5, 0.5);
        bits3(name, "origin", go, *o);
        bits3(name, "normal", gn, *n);
        bits3(name, "t_u", gtu, *tu);
        bits3(name, "t_v", gtv, *tv);
        bits(name, "E_u", ch.e_u, *e_u);
        bits(name, "E_v", ch.e_v, *e_v);
    }
}

#[test]
fn a_region_port_seats_across_an_instance_with_its_inset() {
    for (name, pipe, _o, _n, _tu, _tv, _eu, _ev, seat) in ROWS {
        let src = SEAT_SRC.replace("PIPE", pipe);
        let prog = aitna_core::parse(&src).expect("parse the seat probe");
        let body = prog
            .iter()
            .find_map(|s| match &s.kind {
                StmtKind::Shape { name, body } if name == "asm" => Some(body),
                _ => None,
            })
            .expect("the asm shape");
        let ir = compile_static(
            "asm",
            body,
            &src,
            None,
            &std::collections::BTreeMap::new(),
            &prog,
        )
        .expect("compile asm");
        let pad = ir
            .parts
            .iter()
            .find(|p| p.id == "pad")
            .expect("the pad part");
        let m = pad.geo["mat"]["m"].as_array().expect("a seat matrix");
        let got = [
            m[3].as_f64().unwrap(),
            m[7].as_f64().unwrap(),
            m[11].as_f64().unwrap(),
        ];
        bits3(name, "seat", got, *seat);
    }
}

#[test]
fn the_stamping_by_seat_insets_each_copy_on_a_curved_host() {
    let prog = aitna_core::parse(STAMP_SRC).expect("parse the stamp probe");
    let body = prog
        .iter()
        .find_map(|s| match &s.kind {
            StmtKind::Shape { name, body } if name == "asm" => Some(body),
            _ => None,
        })
        .expect("the asm shape");
    let ir = compile_static(
        "asm",
        body,
        STAMP_SRC,
        None,
        &std::collections::BTreeMap::new(),
        &prog,
    )
    .expect("compile the stamp probe");
    for (id, want) in STAMP_SEATS {
        let p = ir
            .parts
            .iter()
            .find(|p| &p.id == id)
            .unwrap_or_else(|| panic!("no part {id}"));
        let m = p.geo["mat"]["m"].as_array().expect("a seat matrix");
        let got = [
            m[3].as_f64().unwrap(),
            m[7].as_f64().unwrap(),
            m[11].as_f64().unwrap(),
        ];
        bits3(id, "seat", got, *want);
    }
}
