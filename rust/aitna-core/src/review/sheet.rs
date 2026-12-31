//! The advice of `W-ZFIGHT` for a FLAT SHEET on a face: a part with no thickness, such as
//! `part spot = disc(0.1)` that an `attach` lays on a plate.
//!
//! A sheet cannot sink into its host, because the host then hides it. The language has a
//! better form: a mark with a `finish`, which paints the shape on the face and adds no
//! geometry. So the row gives the lines of THIS program that replace the part.
//!
//! The rule never shows a line that the checker refuses. It writes the new program, checks
//! it and compiles it, and it gives the lines only when both accept it and no part is lost.
//! Where a decal cannot do the work of the part (a joint, another part on it, an edge past
//! the face, a see-through material), the advice is a thickness, proved in the same way.
//!
//! The reference has no twin of the advice: the differential grades the pair, and the text
//! is for the author.

use std::collections::BTreeSet;

use crate::ast::{Expr, ExprKind, NamedTag, Stmt, StmtKind};
use crate::ir::AssetIR;
use crate::mat4::Vec3;
use crate::realize::Mesh;
use crate::token::Span;

use super::Motion;

/// The area of `mesh` when all of it lies in one plane with the normal `n`, else `None`.
fn flat_area(mesh: &Mesh, n: Vec3) -> Option<f64> {
    let p0 = *mesh.pos.first()?;
    let along = |p: &Vec3| (0..3).map(|k| (p[k] - p0[k]) * n[k]).sum::<f64>();
    let size = mesh.pos.iter().map(|p| super::dist(*p, p0)).fold(0.0, f64::max);
    if size == 0.0 || mesh.pos.iter().any(|p| along(p).abs() > 1e-6 * size) {
        return None;
    }
    let area = |t: &[u32; 3]| {
        let [a, b, c] = t.map(|i| mesh.pos[i as usize]);
        let (u, v) = ([b[0] - a[0], b[1] - a[1], b[2] - a[2]], [c[0] - a[0], c[1] - a[1], c[2] - a[2]]);
        let x = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
        // one side of the sheet: a two-sided mesh holds each triangle twice
        ((0..3).map(|k| x[k] * n[k]).sum::<f64>() / 2.0).max(0.0)
    };
    Some(mesh.tris.iter().map(area).sum())
}

/// The advice for a coincident pair, `(name, mesh)` each, that shares `area` in a plane
/// with the normal `n`. `None` when neither part is a sheet.
pub(super) fn advice(
    a: (&str, &Mesh),
    b: (&str, &Mesh),
    n: Vec3,
    area: f64,
    ir: &AssetIR,
    source: Option<&Motion<'_>>,
) -> Option<String> {
    let (sheet, mesh, size) = [a, b].into_iter().find_map(|(p, m)| Some((p, m, flat_area(m, n)?)))?;
    let plain = format!(
        "'{sheet}' is a flat sheet. Paint the shape on the face as a mark with a `finish`, or \
         give the sheet a thickness with `thicken`."
    );
    let Some(src) = source else { return Some(plain) };
    let find = src.body.iter().find_map(|st| match &st.kind {
        StmtKind::Named { tag: NamedTag::Part, name, value } if name == sheet => Some((st, value)),
        _ => None,
    });
    let Some((part, value)) = find else { return Some(plain) };
    // an edge past the face cannot be painted on it
    let inside = area > 0.999 * size;
    if let Some(lines) = inside.then(|| decal(sheet, part, value, ir, src)).flatten() {
        return Some(lines);
    }
    let size = mesh.pos.iter().map(|p| super::dist(*p, mesh.pos[0])).fold(0.0, f64::max);
    // one figure that the author can read: 0.002 and not 0.00183
    let thick = 10f64.powf((size * 0.01).log10().floor());
    let line = format!("part {sheet} = ({}) |> thicken({thick})", text(src.src, value.span)?);
    let new = edit(src.src, &[(part.span, line.clone())]);
    Some(if accepted(&new, src, ir, None) {
        format!("'{sheet}' is a flat sheet. Give it a thickness: `{line}`.")
    } else {
        plain
    })
}

fn text(src: &str, span: Span) -> Option<&str> {
    src.get(span.start as usize..span.end as usize).map(str::trim)
}

/// `src` with each span replaced. The spans do not overlap.
fn edit(src: &str, edits: &[(Span, String)]) -> String {
    let mut edits: Vec<_> = edits.iter().collect();
    edits.sort_by_key(|(s, _)| std::cmp::Reverse(s.start));
    let mut out = src.to_string();
    for (span, new) in edits {
        out.replace_range(span.start as usize..span.end as usize, new);
    }
    out
}

/// The lines that make the part `sheet` a decal.
fn decal(sheet: &str, part: &Stmt, value: &Expr, ir: &AssetIR, src: &Motion<'_>) -> Option<String> {
    let ExprKind::Call { head, .. } = &value.kind else { return None };
    // the shapes that a mark takes
    if !matches!(&head.kind, ExprKind::Name(h) if h == "disc" || h == "quad") {
        return None;
    }
    let mut seats = src.body.iter().filter_map(|st| match &st.kind {
        StmtKind::Attach { subject, to: Some(to), by: None, at, roll: None, flip: false }
            if matches!(&subject.kind, ExprKind::Name(n) if n == sheet) =>
        {
            Some((st, to, at.as_ref()))
        }
        _ => None,
    });
    let (seat, to, at) = seats.next().filter(|_| seats.next().is_none())?;
    let place = match at {
        Some(at) => format!("({}) @ {}", text(src.src, to.span)?, text(src.src, at.span)?),
        None => {
            let ExprKind::At(face, uv) = &to.kind else { return None };
            format!("({}) @ {}", text(src.src, face.span)?, text(src.src, uv.span)?)
        }
    };
    let see_through = ir.finishes.iter().any(|f| {
        let m = &f["material"];
        f["target"][1] == sheet
            && (m["transmission"].as_f64().is_some_and(|t| t > 0.0) || m["alpha"].as_f64().is_some_and(|a| a < 1.0))
    });
    if see_through {
        return None;
    }
    let mark = format!("surface {sheet} = {} on {place}", text(src.src, value.span)?);
    let paint = src.body.iter().find(|st| {
        matches!(&st.kind, StmtKind::Finish { subject, .. }
            if matches!(&subject.kind, ExprKind::Name(n) if n == sheet))
    });
    let (new, shown) = match paint {
        Some(p) => (mark.clone(), format!("`{}` stays", text(src.src, p.span)?)),
        None => {
            let clay = format!("finish {sheet} with:material(base_colour: (0.8, 0.8, 0.8))");
            (format!("{mark}\n  {clay}"), format!("add `{clay}`"))
        }
    };
    let program = edit(src.src, &[(part.span, new), (seat.span, String::new())]);
    accepted(&program, src, ir, Some(sheet)).then(|| {
        format!(
            "'{sheet}' is a flat sheet, so paint it on the face. Replace its `part` line with \
             `{mark}`, remove its `attach` line, and {shown}."
        )
    })
}

/// Do the checker and the compile accept `new`, and does it keep each part except `gone`?
fn accepted(new: &str, src: &Motion<'_>, ir: &AssetIR, gone: Option<&str>) -> bool {
    let Ok(program) = crate::parse(new) else { return false };
    let dir = src.base_dir.unwrap_or(std::path::Path::new("."));
    let found = crate::sem::check_in_with(&program, dir, src.resolver.clone());
    if found.iter().any(|d| crate::sem::severity(d.code) == "error") || !crate::checker::check(&program).is_empty() {
        return false;
    }
    let body = program.iter().find_map(|st| match &st.kind {
        StmtKind::Shape { name, body } if name == src.shape => Some(body),
        _ => None,
    });
    let Some(body) = body else { return false };
    let built = Motion { body, src: new, program: &program, ..*src }.compile(&[]);
    built.is_ok_and(|now| {
        let names = |ir: &AssetIR| -> BTreeSet<String> { ir.parts.iter().map(|p| p.id.clone()).collect() };
        let mut want = names(ir);
        gone.map(|g| want.remove(g));
        now.skips.len() <= ir.skips.len() && names(&now) == want
    })
}
