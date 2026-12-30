//! Blender-free face-selector synthesis for the IDE paint tool.
//!
//! A request names a realized part and a point in the part's baked world space.
//! The core resolves the nearest triangle, generates authorable selectors, and
//! forward-tests every candidate against the same Rust mesh selector used by
//! finish realization.  Candidates carry their selected triangle coordinates so
//! the browser can render the familiar paint preview without face indices.

use crate::geo::Geo;
use crate::ir::AssetIR;
use crate::mat4::Vec3;
use crate::realize::{realize_value, Mesh};
use crate::select;

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize, PartialEq)]
pub struct Candidate {
    pub text: Option<String>,
    pub kind: String,
    pub faces: usize,
    pub family: bool,
    pub tris: Vec<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub span: Option<[u32; 4]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub suggest: Option<String>,
}

fn sub(a: Vec3, b: Vec3) -> Vec3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn dot(a: Vec3, b: Vec3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: Vec3, b: Vec3) -> Vec3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn norm(v: Vec3) -> f64 {
    (dot(v, v)).sqrt()
}
fn unit(v: Vec3) -> Vec3 {
    let n = norm(v);
    if n > 1e-12 {
        [v[0] / n, v[1] / n, v[2] / n]
    } else {
        [0.0, 0.0, 1.0]
    }
}

fn tri(mesh: &Mesh, index: usize) -> [Vec3; 3] {
    let [a, b, c] = mesh.tris[index];
    [
        mesh.pos[a as usize],
        mesh.pos[b as usize],
        mesh.pos[c as usize],
    ]
}
fn tri_normal(mesh: &Mesh, index: usize) -> Vec3 {
    let [a, b, c] = tri(mesh, index);
    unit(cross(sub(b, a), sub(c, a)))
}
fn tri_center(mesh: &Mesh, index: usize) -> Vec3 {
    let [a, b, c] = tri(mesh, index);
    [
        (a[0] + b[0] + c[0]) / 3.0,
        (a[1] + b[1] + c[1]) / 3.0,
        (a[2] + b[2] + c[2]) / 3.0,
    ]
}

/// Squared distance from a point to one triangle (Ericson, *Real-Time Collision
/// Detection*, closest-point regions). This matches Blender's nearest-polygon
/// intent rather than guessing from a triangle centre.
pub(crate) fn point_tri_dist2(point: Vec3, [a, b, c]: [Vec3; 3]) -> f64 {
    let ab = sub(b, a);
    let ac = sub(c, a);
    let ap = sub(point, a);
    let d1 = dot(ab, ap);
    let d2 = dot(ac, ap);
    if d1 <= 0.0 && d2 <= 0.0 {
        return dot(ap, ap);
    }
    let bp = sub(point, b);
    let d3 = dot(ab, bp);
    let d4 = dot(ac, bp);
    if d3 >= 0.0 && d4 <= d3 {
        return dot(bp, bp);
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        let v = d1 / (d1 - d3);
        let q = [a[0] + v * ab[0], a[1] + v * ab[1], a[2] + v * ab[2]];
        let x = sub(point, q);
        return dot(x, x);
    }
    let cp = sub(point, c);
    let d5 = dot(ab, cp);
    let d6 = dot(ac, cp);
    if d6 >= 0.0 && d5 <= d6 {
        return dot(cp, cp);
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        let w = d2 / (d2 - d6);
        let q = [a[0] + w * ac[0], a[1] + w * ac[1], a[2] + w * ac[2]];
        let x = sub(point, q);
        return dot(x, x);
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        let bc = sub(c, b);
        let w = (d4 - d3) / ((d4 - d3) + (d5 - d6));
        let q = [b[0] + w * bc[0], b[1] + w * bc[1], b[2] + w * bc[2]];
        let x = sub(point, q);
        return dot(x, x);
    }
    let denom = 1.0 / (va + vb + vc);
    let v = vb * denom;
    let w = vc * denom;
    let q = [
        a[0] + ab[0] * v + ac[0] * w,
        a[1] + ab[1] * v + ac[1] * w,
        a[2] + ab[2] * v + ac[2] * w,
    ];
    let x = sub(point, q);
    dot(x, x)
}

fn nearest(mesh: &Mesh, point: Vec3) -> Option<usize> {
    (0..mesh.tris.len()).min_by(|&a, &b| {
        point_tri_dist2(point, tri(mesh, a))
            .partial_cmp(&point_tri_dist2(point, tri(mesh, b)))
            .unwrap_or(std::cmp::Ordering::Equal)
    })
}

fn snap(v: Vec3) -> Vec3 {
    let v = unit(v);
    let c = 10f64.to_radians().cos();
    for axis in [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]] {
        let d = dot(v, axis);
        if d >= c {
            return axis;
        }
        if d <= -c {
            return [-axis[0], -axis[1], -axis[2]];
        }
    }
    v
}
fn vec_text(v: Vec3) -> String {
    v.map(|x| {
        let n = (x * 1000.0).round() / 1000.0;
        if n == n.round() {
            format!("{}", n as i64)
        } else {
            n.to_string()
        }
    })
    .join(", ")
}
fn tris(mesh: &Mesh, faces: &[usize]) -> Vec<f64> {
    faces
        .iter()
        .flat_map(|&i| tri(mesh, i).into_iter().flatten())
        .map(|x| (x * 100000.0).round() / 100000.0)
        .collect()
}

/// The synthesizer reports authored mesh faces, not its internal triangles.
/// `realize::Mesh` is triangulated, whereas Blender keeps the coplanar triangles
/// of a quad (or an n-gon) as one polygon.  `planar_faces` recovers that stable
/// authored cardinality without changing the render wire format.
fn face_count(mesh: &Mesh, faces: &[usize]) -> usize {
    let selected: std::collections::BTreeSet<usize> = faces.iter().copied().collect();
    let mut covered = std::collections::BTreeSet::new();
    let mut count = 0;
    for planar in select::planar_faces(mesh) {
        if planar.iter().any(|index| selected.contains(index)) {
            count += 1;
            covered.extend(planar);
        }
    }
    // Degenerate triangles do not belong to a planar region. They remain real
    // selectable faces, so count each one rather than silently under-reporting.
    count + selected.difference(&covered).count()
}
fn flat(mesh: &Mesh, faces: &[usize]) -> bool {
    let Some(&first) = faces.first() else {
        return false;
    };
    let n = tri_normal(mesh, first);
    faces
        .iter()
        .all(|&i| dot(n, tri_normal(mesh, i)) >= 6f64.to_radians().cos())
}
fn add(
    out: &mut Vec<Candidate>,
    hit: usize,
    text: String,
    kind: &str,
    family: bool,
    faces: Vec<usize>,
    mesh: &Mesh,
) {
    if !faces.contains(&hit)
        || faces.is_empty()
        || out.iter().any(|c| c.text.as_deref() == Some(&text))
    {
        return;
    }
    out.push(Candidate {
        text: Some(text),
        kind: kind.to_string(),
        faces: face_count(mesh, &faces),
        family,
        tris: tris(mesh, &faces),
        span: None,
        suggest: None,
    });
}

fn prim_kind(g: &Geo) -> Option<&str> {
    match g {
        Geo::Prim { kind, .. } => Some(kind),
        Geo::Xf {
            child: Some(child), ..
        }
        | Geo::Shell {
            child: Some(child), ..
        } => prim_kind(child),
        _ => None,
    }
}

/// Synthesize the non-provenance selector tiers for one compiled asset. Source
/// occurrence/provenance candidates are added by the source-aware entry point.
pub fn synthesize_asset(
    asset: &AssetIR,
    part: &str,
    point: Vec3,
    normal: Option<Vec3>,
) -> Result<Vec<Candidate>, String> {
    let node = asset
        .parts
        .iter()
        .find(|node| node.id == part || node.id.starts_with(&format!("{part}::")))
        .ok_or_else(|| format!("part {part:?} not found"))?;
    let Some(mesh) = realize_value(&node.geo)? else {
        return Ok(Vec::new());
    };
    let Some(hit) = nearest(&mesh, point) else {
        return Ok(Vec::new());
    };
    let normal = snap(normal.unwrap_or_else(|| tri_normal(&mesh, hit)));
    let mut out = Vec::new();
    let planar = select::on_plane(
        &mesh,
        tri_center(&mesh, hit),
        normal,
        select::NORMAL_TOL_DEG,
    );
    if !planar.is_empty() && select::components(&mesh, &planar) == 1 && flat(&mesh, &planar) {
        add(
            &mut out,
            hit,
            format!("planar(normal: ({})) on {part}", vec_text(normal)),
            "planar",
            false,
            planar,
            &mesh,
        );
    }
    let family = select::by_normal(&mesh, normal, select::NORMAL_TOL_DEG);
    add(
        &mut out,
        hit,
        format!("faces({part}, normal: ({}))", vec_text(normal)),
        "faces",
        true,
        family,
        &mesh,
    );
    let dims = {
        let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
        for p in &mesh.pos {
            for k in 0..3 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
        [hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]]
    };
    let mut sorted = dims;
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let geo = serde_json::from_value::<Geo>(node.geo.clone());
    if let (true, Ok(geo)) = (sorted[2] > 1e-6 && sorted[0] < 0.25 * sorted[2], &geo) {
        for (name, front) in [("front", true), ("back", false)] {
            add(
                &mut out,
                hit,
                format!("{part}.{name}"),
                "side",
                false,
                select::side(&mesh, geo, front),
                &mesh,
            );
        }
    }
    if let Ok(geo) = geo {
        if let Some(kind) = prim_kind(&geo) {
            let head = match kind {
                "cyl" | "prism" => Some("cylindrical"),
                "cone" => Some("conical"),
                "sphere" => Some("spherical"),
                _ => None,
            };
            if let Some(head) = head {
                // Use the exact forward resolver that finish realization uses:
                // a curved selector means the complete lateral wall, not the
                // clicked normal's half of that wall.
                let faces = crate::finish::lateral(&mesh, [0.0, 0.0, 1.0], head, "outward");
                add(
                    &mut out,
                    hit,
                    format!("{head}(axis: (0, 0, 1)) on {part}"),
                    head,
                    true,
                    faces,
                    &mesh,
                );
            }
        }
    }
    out.sort_by_key(|a| (a.faces, a.family));
    Ok(out)
}

fn line_col(source: &str, offset: u32) -> (u32, u32) {
    let before = &source[..(offset as usize).min(source.len())];
    (
        before.bytes().filter(|b| *b == b'\n').count() as u32 + 1,
        before.rsplit('\n').next().unwrap_or("").chars().count() as u32 + 1,
    )
}

fn expr_span(source: &str, expr: &crate::ast::Expr) -> [u32; 4] {
    let (line, col) = line_col(source, expr.span.start);
    let (end_line, end_col) = line_col(source, expr.span.end);
    [line, col, end_line, end_col]
}

fn walk_expr<'a>(expr: &'a crate::ast::Expr, out: &mut Vec<&'a crate::ast::Expr>) {
    use crate::ast::ExprKind;
    out.push(expr);
    match &expr.kind {
        ExprKind::Unary(_, x) | ExprKind::Field(x, _) => walk_expr(x, out),
        ExprKind::Bin(_, a, b)
        | ExprKind::Range(a, b)
        | ExprKind::At(a, b)
        | ExprKind::Pipe(a, b)
        | ExprKind::Subscript(a, b) => {
            walk_expr(a, out);
            walk_expr(b, out);
        }
        ExprKind::Call { head, pos, named } => {
            walk_expr(head, out);
            for x in pos {
                walk_expr(x, out);
            }
            for (_, x) in named {
                walk_expr(x, out);
            }
        }
        ExprKind::Clause { head, arg, .. } => {
            walk_expr(head, out);
            walk_expr(arg, out);
        }
        ExprKind::Vec(items) | ExprKind::List(items) => {
            for x in items {
                walk_expr(x, out);
            }
        }
        ExprKind::Closure { body, .. } => {
            for local in &body.locals {
                if let crate::ast::StmtKind::Let { value, .. } = &local.kind {
                    walk_expr(value, out);
                }
            }
            walk_expr(&body.result, out);
        }
        ExprKind::Num(_)
        | ExprKind::Str(_)
        | ExprKind::Sort(_)
        | ExprKind::Empty(_)
        | ExprKind::Name(_) => {}
    }
}

fn suggest(expr: &crate::ast::Expr) -> String {
    use crate::ast::ExprKind;
    match &expr.kind {
        ExprKind::Call { head, .. } => match &head.kind {
            ExprKind::Name(name)
                if matches!(
                    name.as_str(),
                    "cyl" | "cone" | "sphere" | "cube" | "box" | "prism"
                ) =>
            {
                name.clone()
            }
            _ => "piece".to_string(),
        },
        ExprKind::Pipe(left, _) => suggest(left),
        _ => "piece".to_string(),
    }
}

/// Source-aware synthesis. In addition to mesh-only selector families, this
/// pass evaluates each named operand in source order and offers the same
/// `faces from <name>` candidates Python offers. The source expression supplies
/// the positional identity for a later unnamed/isolable pass; no IR wire field
/// is required or changed.
#[allow(clippy::too_many_arguments)]
pub fn synthesize_source(
    source: &str,
    path: &str,
    part: &str,
    point: Vec3,
    normal: Option<Vec3>,
    shape: Option<&str>,
    values: &str,
    base_dir: Option<&std::path::Path>,
    resolver: &crate::modules::Resolver,
) -> Result<(Vec<Candidate>, String), String> {
    let build = crate::picks::open(source, path, shape, values, base_dir, resolver)
        .map_err(|e| e.to_string())?;
    let (program, params, resolver) = (build.program, &build.params, &build.resolver);
    let (shape_name, body) = crate::ide::pick_shape(&program, path, shape)?;
    // A paint hit only needs part geometry. Appearance declarations are left
    // out so an unsupported or half-edited material cannot prevent selecting a
    // face and authoring its replacement finish.
    let geometry_body: Vec<crate::ast::Stmt> = body
        .iter()
        .filter(|statement| {
            !matches!(
                statement.kind,
                crate::ast::StmtKind::Finish { .. } | crate::ast::StmtKind::Relief { .. }
            )
        })
        .cloned()
        .collect();
    let asset = crate::compile::compile_static_with_params(
        shape_name,
        &geometry_body,
        source,
        Some(path),
        params,
        &program,
        base_dir,
        resolver,
    )?;
    let node = asset
        .parts
        .iter()
        .find(|node| node.id == part || node.id.starts_with(&format!("{part}::")))
        .ok_or_else(|| format!("part {part:?} not found"))?;
    let Some(mesh) = realize_value(&node.geo)? else {
        return Ok((Vec::new(), shape_name.to_string()));
    };
    let Some(hit) = nearest(&mesh, point) else {
        return Ok((Vec::new(), shape_name.to_string()));
    };
    let part_geo: crate::geo::Geo =
        serde_json::from_value(node.geo.clone()).map_err(|e| format!("geo decode: {e}"))?;
    let snapped = snap(normal.unwrap_or_else(|| tri_normal(&mesh, hit)));
    let mut out = synthesize_asset(&asset, part, point, Some(snapped))?;
    let mut env = crate::eval::Env::from_body_with_params(
        &geometry_body,
        params.iter().map(|(k, v)| (k.clone(), v.clone())).collect(),
    );
    env.add_file_lets(&program);
    let mut isolable = Vec::new();
    for statement in &geometry_body {
        let crate::ast::StmtKind::Let { name, value, .. } = &statement.kind else {
            continue;
        };
        let Ok(geo) = env.eval(value).and_then(crate::eval::Val::geo) else {
            continue;
        };
        let faces = select::faces_from(&mesh, &part_geo, &geo);
        if !faces.contains(&hit) {
            continue;
        }
        add(
            &mut out,
            hit,
            format!("faces from {name}(normal: ({}))", vec_text(snapped)),
            "provenance",
            false,
            faces.clone(),
            &mesh,
        );
        add(
            &mut out,
            hit,
            format!("faces from {name}"),
            "provenance",
            true,
            faces,
            &mesh,
        );
    }
    // An unnamed proper subexpression that accounts for the clicked triangles
    // becomes the naming-path candidate. It is deliberately keyed by its AST
    // span, not its structural Geo hash: two identical source occurrences stay
    // separately nameable, matching Python's positional provenance rule.
    for statement in &geometry_body {
        let crate::ast::StmtKind::Named {
            tag: crate::ast::NamedTag::Part,
            value,
            ..
        } = &statement.kind
        else {
            continue;
        };
        let mut expressions = Vec::new();
        walk_expr(value, &mut expressions);
        for expression in expressions.into_iter().skip(1) {
            // A reference to an existing `let` is already nameable. Python's
            // reverse lookup routes it through the provenance tier; offering it
            // as an unnamed span would make the UI try to hoist `peg` itself.
            if matches!(expression.kind, crate::ast::ExprKind::Name(_)) {
                continue;
            }
            let Ok(geo) = env.eval(expression).and_then(crate::eval::Val::geo) else {
                continue;
            };
            let faces = select::faces_from(&mesh, &part_geo, &geo);
            if !faces.contains(&hit) || faces.len() >= mesh.tris.len() {
                continue;
            }
            let span = expr_span(source, expression);
            isolable.push(Candidate {
                text: None,
                kind: "isolable".to_string(),
                faces: face_count(&mesh, &faces),
                family: false,
                tris: tris(&mesh, &faces),
                span: Some(span),
                suggest: Some(suggest(expression)),
            });
        }
    }
    // Each Python face carries the span of its leaf primitive. A transformed
    // inline primitive can be represented by several AST nodes with the same
    // selected triangles; retain only the narrowest source occurrence. This
    // also means the naming modal receives one unambiguous positional target.
    isolable.sort_by_key(|candidate| {
        let span = candidate.span.unwrap_or([0; 4]);
        let width = (span[2] - span[0]) * 1_000_000 + span[3] - span[1];
        (candidate.faces, width, span)
    });
    if let Some(candidate) = isolable.into_iter().next() {
        out.push(candidate);
    }
    out.sort_by_key(|a| (a.faces, a.family));
    Ok((out, shape_name.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn synth(source: &str, part: &str, point: Vec3) -> Vec<Candidate> {
        synthesize_source(
            source,
            "fixture.aitna",
            part,
            point,
            None,
            None,
            "",
            None,
            &crate::modules::Resolver::default(),
        )
        .unwrap()
        .0
    }

    #[test]
    fn flat_and_curved_hits_offer_the_right_selector_tiers() {
        let cube = synth("c = shape {\n  part b = cube(1)\n}\n", "b", [0.5, 0.0, 0.0]);
        assert!(cube
            .iter()
            .any(|c| c.kind == "planar" && c.faces == 1 && c.tris.len() % 9 == 0));
        let cyl = synth(
            "c = shape {\n  part can = cyl(0.4, 1.2)\n}\n",
            "can",
            [0.4, 0.0, 0.2],
        );
        assert!(cyl.iter().any(|c| c.kind == "cylindrical"));
        assert!(!cyl.iter().any(|c| c.kind == "planar"));
    }

    #[test]
    fn named_operand_is_forward_tested_as_provenance() {
        let source =
            "s = shape {\n  let peg: Solid = cyl(0.18, 1.4)\n  part body = cube(1) ∪ peg\n}\n";
        let got = synth(source, "body", [0.18, 0.0, 0.62]);
        assert!(
            got.iter().any(|c| c.kind == "provenance"
                && c.text.as_deref().is_some_and(|text| text.contains("peg"))),
            "{got:?}"
        );
        assert!(got
            .windows(2)
            .all(|w| (w[0].faces, w[0].family) <= (w[1].faces, w[1].family)));
        assert!(
            !got.iter().any(|c| c.kind == "isolable"),
            "a reference to a named operand must not be offered for re-naming: {got:?}"
        );
    }

    #[test]
    fn unnamed_operand_returns_one_leaf_positional_span() {
        let source = "s = shape {\n  part body = cube(1) ∪ (cyl(0.18, 1.4) |> move((0, 0, 0)))\n}\n";
        let got = synth(source, "body", [0.18, 0.0, 0.62]);
        let isolable: Vec<_> = got.iter().filter(|c| c.kind == "isolable").collect();
        assert_eq!(isolable.len(), 1, "{got:?}");
        let isolable = isolable[0];
        assert_eq!(isolable.suggest.as_deref(), Some("cyl"));
        // This is the exact positional span returned by Python's Blender
        // synthesizer for the same source and hit, rather than the enclosing
        // transform or structural identity of an equivalent cylinder.
        assert_eq!(isolable.span, Some([2, 26, 2, 40]));
    }
}
