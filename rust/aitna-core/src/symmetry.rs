//! Lints on symmetry that is written by hand (the symmetry plan, slice 0).
//!
//! `I-CYCLE`: the body of a layout reads its copy index only through `mod(i, k)`, so the
//! copies repeat after `k`. A list says that with no index: `of [a, b]`.
//!
//! `W-PHASE-SEAM`: copies on a closed ring, or the two sides of a `mirror`, take a phase that
//! does not come back to where it began. The motion then has a jump between the last copy and
//! the first.
//!
//! `W-ALTERNATE`: a list goes round a closed layout and does not come out even, so the pattern
//! breaks where the last copy meets the first.
//!
//! `aitna/symmetry_lints.py` is the twin, step for step.

use std::collections::{BTreeMap, HashSet};
use std::f64::consts::{PI, TAU};

use crate::ast::{Block, Expr, ExprKind, NamedTag, Stmt, StmtKind};
use crate::fold::const_num;
use crate::tree::expr_children;
use crate::token::Span;

/// Layouts that take a list in `of`, and cycle through it copy by copy.
const CYCLE_HEADS: [&str; 5] = ["linear", "ring", "radial", "grid", "place"];
/// A longer list is not shorter than the index.
const MAX_CYCLE: f64 = 6.0;
const DEPTH: u32 = 32;

type Names<'a> = BTreeMap<&'a str, &'a Expr>;

/// A call under its clauses: the head name, the arguments and the operand of `of`.
struct Layout<'a> {
    head: &'a str,
    pos: &'a [Expr],
    named: &'a [(String, Expr)],
    of: Option<&'a Expr>,
    along: Option<&'a Expr>,
}

fn layout(mut e: &Expr) -> Option<Layout<'_>> {
    let (mut of, mut along) = (None, None);
    loop {
        match &e.kind {
            ExprKind::Clause { word, head, arg } => {
                if word == "of" {
                    of = Some(&**arg);
                } else if word == "along" {
                    along = Some(&**arg);
                }
                e = head;
            }
            ExprKind::Call { head, pos, named } => {
                let ExprKind::Name(head) = &head.kind else { return None };
                return Some(Layout { head, pos, named, of, along });
            }
            _ => return None,
        }
    }
}

/// `(i, body)` of `head(…) of { i -> body }`. A binder of the sort `Frame` is the frame of the
/// copy and not its index.
fn binder<'a>(l: &Layout<'a>) -> Option<(&'a str, &'a Block)> {
    let ExprKind::Closure { params, body } = &l.of?.kind else { return None };
    let (name, sort) = params.first()?;
    (sort.as_deref() != Some("Frame")).then_some((name.as_str(), &**body))
}

fn block_children(b: &Block) -> Vec<&Expr> {
    let mut out: Vec<&Expr> = b
        .locals
        .iter()
        .filter_map(|s| match &s.kind {
            StmtKind::Let { value, .. } | StmtKind::Def { value, .. } => Some(value),
            StmtKind::Fn { body, .. } => Some(body),
            _ => None,
        })
        .collect();
    out.push(&b.result);
    out
}

fn children(e: &Expr) -> Vec<&Expr> {
    let mut out = Vec::new();
    expr_children(e, &mut out);
    out
}

/// True when something inside the body gives `name` a second meaning.
fn block_rebinds(b: &Block, name: &str) -> bool {
    b.locals.iter().any(|s| match &s.kind {
        StmtKind::Let { name: n, .. } | StmtKind::Def { name: n, .. } => n == name,
        StmtKind::Fn { name: n, params, .. } => n == name || params.iter().any(|p| p.0 == name),
        _ => false,
    }) || block_children(b).into_iter().any(|e| rebinds(e, name))
}

fn rebinds(e: &Expr, name: &str) -> bool {
    if let ExprKind::Closure { params, body } = &e.kind {
        return params.iter().any(|p| p.0 == name) || block_rebinds(body, name);
    }
    children(e).into_iter().any(|c| rebinds(c, name))
}

/// `k` when each use of the index `name` in the body is inside `mod(name, k)` with one literal
/// `k`, so the body has the period `k`.
fn cycle_length(body: &Block, name: &str) -> Option<usize> {
    fn walk(e: &Expr, name: &str, ks: &mut Vec<f64>) -> bool {
        match &e.kind {
            ExprKind::Name(id) => return id != name,
            ExprKind::Call { head, pos, named } if named.is_empty() => {
                if let (ExprKind::Name(h), [a, b]) = (&head.kind, pos.as_slice()) {
                    if let (ExprKind::Name(id), ExprKind::Num(k)) = (&a.kind, &b.kind) {
                        if h == "mod" && id == name {
                            ks.extend(const_num(k));
                            return true;
                        }
                    }
                }
            }
            _ => {}
        }
        children(e).into_iter().all(|c| walk(c, name, ks))
    }
    let mut ks = Vec::new();
    if block_rebinds(body, name) || !block_children(body).into_iter().all(|e| walk(e, name, &mut ks)) {
        return None;
    }
    let k = *ks.first()?;
    (ks.iter().all(|x| *x == k) && k == k.floor() && (2.0..=MAX_CYCLE).contains(&k))
        .then_some(k as usize)
}

fn cycle_message(head: &str, name: &str, k: usize) -> String {
    let list = ["a", "b", "c", "d", "e", "f"][..k].join(", ");
    format!(
        "copy `{name}` of this `{head}` depends on `mod({name}, {k})` only, so the copies repeat \
         after {k}. A list says it with no index: `{head}(…) of [{list}]`, where each entry is the \
         body for one value of `mod({name}, {k})`. (--no-improve to silence.)"
    )
}

/// The `angle` params that this shape drives with `animate … loop`.
fn loop_drivers(body: &[Stmt]) -> HashSet<&str> {
    let looped: HashSet<&str> = body
        .iter()
        .filter_map(|s| match &s.kind {
            StmtKind::Animate { name, mode, .. } if mode.as_deref() == Some("loop") => {
                Some(name.as_str())
            }
            _ => None,
        })
        .collect();
    body.iter()
        .filter_map(|s| match &s.kind {
            StmtKind::Param { name, kind, .. } if kind.as_deref() == Some("angle") => {
                Some(name.as_str())
            }
            _ => None,
        })
        .filter(|n| looped.contains(n))
        .collect()
}

/// The value of `e` with the params at their defaults. `at` is the index and its value,
/// `lets` the `let`s of the body of the layout, `names` those of the shape.
fn value(
    e: &Expr,
    at: Option<(&str, f64)>,
    lets: &Names<'_>,
    names: &Names<'_>,
    depth: u32,
) -> Option<f64> {
    if depth > DEPTH {
        return None;
    }
    let ev = |x: &Expr| value(x, at, lets, names, depth + 1);
    match &e.kind {
        ExprKind::Num(s) => const_num(s),
        ExprKind::Name(id) => match id.as_str() {
            n if at.is_some_and(|a| a.0 == n) => at.map(|a| a.1),
            n if lets.contains_key(n) => ev(lets[n]),
            "pi" => Some(PI),
            "tau" => Some(TAU),
            n => value(names.get(n)?, None, &Names::new(), names, depth + 1),
        },
        ExprKind::Unary(op, x) => {
            let x = ev(x)?;
            match op.as_str() {
                "neg" | "-" => Some(-x),
                "°" => Some(x * (PI / 180.0)),
                "◌" => Some(x * TAU),
                _ => None,
            }
        }
        ExprKind::Bin(op, a, b) => {
            let (a, b) = (ev(a)?, ev(b)?);
            match op.as_str() {
                "+" => Some(a + b),
                "-" => Some(a - b),
                "*" => Some(a * b),
                "/" if b != 0.0 => Some(a / b),
                _ => None,
            }
        }
        ExprKind::Call { head, pos, named } if named.is_empty() => {
            let ExprKind::Name(h) = &head.kind else { return None };
            let xs: Vec<f64> = pos.iter().map(ev).collect::<Option<_>>()?;
            match (h.as_str(), xs.as_slice()) {
                ("mod", [a, b]) if *b != 0.0 => Some(a - b * (a / b).floor()),
                ("floor", [a]) => Some(a.floor()),
                ("deg", [a]) => Some(a * PI / 180.0),
                _ => None,
            }
        }
        _ => None,
    }
}

/// True when `e` reads one of `names`, also through the `let`s of the body.
fn reads(e: &Expr, names: &HashSet<&str>, lets: &Names<'_>, depth: u32) -> bool {
    if depth > DEPTH {
        return false;
    }
    if let ExprKind::Name(id) = &e.kind {
        return names.contains(id.as_str())
            || lets.get(id.as_str()).is_some_and(|x| reads(x, names, lets, depth + 1));
    }
    children(e).into_iter().any(|c| reads(c, names, lets, depth + 1))
}

/// Each expression that a layout adds to a driver, or subtracts from it, for one copy: the
/// `i * step` of `gait + i * step`.
fn phase_steps<'a>(
    e: &'a Expr,
    index: &HashSet<&str>,
    drivers: &HashSet<&str>,
    lets: &Names<'_>,
    out: &mut Vec<&'a Expr>,
) {
    if let ExprKind::Bin(op, l, r) = &e.kind {
        if op == "+" || op == "-" {
            for (a, b) in [(l, r), (r, l)] {
                if reads(a, drivers, lets, 0)
                    && !reads(a, index, lets, 0)
                    && reads(b, index, lets, 0)
                    && !reads(b, drivers, lets, 0)
                {
                    out.push(b);
                }
            }
        }
    }
    for c in children(e) {
        phase_steps(c, index, drivers, lets, out);
    }
}

/// The number of copies when the layout closes on itself: a `ring` or a `radial`, also as the
/// frames of a `place`, and 2 for a `mirror`.
fn ring_count(l: &Layout<'_>, names: &Names<'_>) -> Option<f64> {
    match l.head {
        "mirror" => Some(2.0),
        "ring" | "radial" => {
            let count = l.named.iter().find(|(k, _)| k == "count").map(|(_, v)| v);
            value(count.or(l.pos.first())?, None, &Names::new(), names, 0)
        }
        "place" => {
            let mut c = l.pos.first()?;
            while let ExprKind::Pipe(left, _) = &c.kind {
                c = left;
            }
            let inner = layout(c)?;
            matches!(inner.head, "ring" | "radial").then(|| ring_count(&inner, names))?
        }
        _ => None,
    }
}

/// True when two expressions have one text, apart from spaces.
fn same(a: &Expr, b: &Expr) -> bool {
    match (&a.kind, &b.kind) {
        (ExprKind::Num(x), ExprKind::Num(y)) => const_num(x) == const_num(y),
        (ExprKind::Name(x), ExprKind::Name(y)) => x == y,
        (ExprKind::Unary(o, x), ExprKind::Unary(p, y)) => o == p && same(x, y),
        (ExprKind::Bin(o, a, b), ExprKind::Bin(p, c, d)) => o == p && same(a, c) && same(b, d),
        (ExprKind::Vec(x), ExprKind::Vec(y)) => {
            x.len() == y.len() && x.iter().zip(y).all(|(p, q)| same(p, q))
        }
        _ => false,
    }
}

/// True when the text shows that a path closes: a `circle` or a `rect`, or a `catmull` or a
/// `polyline` whose list ends at its first point.
fn closed_path(mut e: &Expr, names: &Names<'_>, depth: u32) -> bool {
    while let ExprKind::Pipe(l, _) = &e.kind {
        e = l;
    }
    if depth > DEPTH {
        return false;
    }
    match &e.kind {
        ExprKind::Name(id) => {
            names.get(id.as_str()).is_some_and(|x| closed_path(x, names, depth + 1))
        }
        ExprKind::Call { head, pos, .. } => match (&head.kind, pos.first().map(|p| &p.kind)) {
            (ExprKind::Name(h), _) if h == "circle" || h == "rect" => true,
            (ExprKind::Name(h), Some(ExprKind::List(p))) if h == "catmull" || h == "polyline" => {
                p.len() > 2 && same(&p[0], &p[p.len() - 1])
            }
            _ => false,
        },
        _ => false,
    }
}

/// `(copies, entries)` when a list goes round a closed layout and does not come out even.
fn list_break(l: &Layout<'_>, names: &Names<'_>) -> Option<(i64, i64)> {
    let ExprKind::List(items) = &l.of?.kind else { return None };
    if items.len() < 2 || l.head == "mirror" {
        return None;
    }
    let row = l.head == "linear"
        && l.pos.len() < 2
        && !l.named.iter().any(|(k, _)| k == "offset")
        && l.along.is_some_and(|p| closed_path(p, names, 0));
    let count = if row {
        let named = l.named.iter().find(|(k, _)| k == "count").map(|(_, v)| v);
        value(named.or(l.pos.first())?, None, &Names::new(), names, 0)?
    } else {
        ring_count(l, names)?
    };
    let (n, k) = (count as i64, items.len() as i64);
    (count == count.floor() && n > k && n % k != 0).then_some((n, k))
}

fn break_message(head: &str, n: i64, k: i64) -> String {
    format!(
        "{n} copies go round this `{head}`, and the list has {k} entries, so the pattern breaks \
         where the last copy meets the first. Use a count that is a multiple of {k}, such as {} or \
         {}",
        n / k * k,
        (n / k + 1) * k
    )
}

/// The turns that a phase takes on the way round, when they are not a whole number.
fn seam_turns(l: &Layout<'_>, drivers: &HashSet<&str>, names: &Names<'_>) -> Option<f64> {
    let (name, body) = binder(l)?;
    if drivers.is_empty() || block_rebinds(body, name) || drivers.iter().any(|d| block_rebinds(body, d)) {
        return None;
    }
    let count = ring_count(l, names).filter(|c| *c >= 2.0)?;
    let lets: Names<'_> = body
        .locals
        .iter()
        .filter_map(|s| match &s.kind {
            StmtKind::Let { name, value, .. } | StmtKind::Def { name, value } => {
                Some((name.as_str(), value))
            }
            _ => None,
        })
        .collect();
    let index = HashSet::from([name]);
    let mut steps = Vec::new();
    for e in block_children(body) {
        phase_steps(e, &index, drivers, &lets, &mut steps);
    }
    steps.into_iter().find_map(|s| {
        let at = |v: f64| value(s, Some((name, v)), &lets, names, 0);
        let turns = (at(count)? - at(0.0)?) / TAU;
        ((turns - (turns + 0.5).floor()).abs() > 1e-6).then_some(turns)
    })
}

/// `format!("{:.3g}")` of Python for a number of turns.
pub(crate) fn three_digits(x: f64) -> String {
    if x == 0.0 {
        return "0".into();
    }
    let e = x.abs().log10().floor() as i32;
    let s = format!("{:.*}", (2 - e).max(0) as usize, x);
    if s.contains('.') {
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    } else {
        s
    }
}

fn seam_message(head: &str, turns: f64) -> String {
    if head == "mirror" {
        return format!(
            "the two sides of this `mirror` are {} of a turn apart in phase. A mirrored pair \
             moves together or in turn, so the step is 0 or a half turn: `{{ i: index -> …(phase: \
             gait + i * 0.5◌) }}`",
            three_digits(turns.abs() / 2.0)
        );
    }
    format!(
        "the phase goes {} turns round this `{head}`, and that is not a whole number. The motion \
         has a jump between the last copy and the first. Give the step as a whole number of waves \
         over the count: `i * waves * tau / count`",
        three_digits(turns.abs())
    )
}

/// One finding: where it is, its code and its message.
pub(crate) type Lint = (Span, &'static str, String);

/// The findings of one shape body. `is_layout` says whether a head still has its
/// built-in meaning there.
pub(crate) fn lints(body: &[Stmt], is_layout: &dyn Fn(&str) -> bool) -> Vec<Lint> {
    let drivers = loop_drivers(body);
    let names: Names<'_> = body
        .iter()
        .filter_map(|s| match &s.kind {
            StmtKind::Param { name, default, .. } => Some((name.as_str(), default.as_ref()?)),
            StmtKind::Let { name, value, .. } | StmtKind::Def { name, value } => {
                Some((name.as_str(), value))
            }
            _ => None,
        })
        .collect();
    let mut out = Vec::new();
    for s in body {
        match &s.kind {
            StmtKind::Let { value: e, .. }
            | StmtKind::Def { value: e, .. }
            | StmtKind::Named { tag: NamedTag::Part, value: e, .. }
            | StmtKind::Fn { body: e, .. } => visit(e, &drivers, &names, is_layout, &mut out),
            _ => {}
        }
    }
    out
}

fn visit(
    e: &Expr,
    drivers: &HashSet<&str>,
    names: &Names<'_>,
    is_layout: &dyn Fn(&str) -> bool,
    out: &mut Vec<Lint>,
) {
    if let Some(l) = layout(e).filter(|l| is_layout(l.head)) {
        if CYCLE_HEADS.contains(&l.head) {
            if let Some((name, k)) = binder(&l).and_then(|(n, b)| Some((n, cycle_length(b, n)?))) {
                out.push((e.span, "I-CYCLE", cycle_message(l.head, name, k)));
            }
        }
        if let Some((n, k)) = list_break(&l, names) {
            out.push((e.span, "W-ALTERNATE", break_message(l.head, n, k)));
        }
        if let Some(turns) = seam_turns(&l, drivers, names) {
            out.push((e.span, "W-PHASE-SEAM", seam_message(l.head, turns)));
        }
        // the clauses and the call are one node: go on with what they hold
        let mut c = e;
        while let ExprKind::Clause { head, arg, .. } = &c.kind {
            visit(arg, drivers, names, is_layout, out);
            c = head;
        }
        for x in children(c) {
            visit(x, drivers, names, is_layout, out);
        }
        return;
    }
    for x in children(e) {
        visit(x, drivers, names, is_layout, out);
    }
}

#[cfg(test)]
mod tests {
    use super::three_digits;

    const LEGS: &str = "leg = shape {
  param phase: angle in 0..tau = 0
  part limb = cube((0.02, 0.02, 0.2))
  joint hip = hinge limb to:(axis(segment((0, -0.1, 0.1), (0, 0.1, 0.1)))) -> a = 0.3 * sin(phase)
}
flap = shape {
  param lift: angle in 0..tau = 0
  part limb = cube((0.02, 0.02, 0.2))
  joint hip = hinge limb to:(axis(segment((0, -0.1, 0.1), (0, 0.1, 0.1)))) -> a: angle in -0.3..0.3
}
";

    /// The codes of these lints on one part, as `run_tests.py` has them for the twin.
    fn codes(part: &str) -> Vec<&'static str> {
        let src = format!(
            "{LEGS}t = shape {{\n  param gait: angle in 0..tau = 0\n  animate gait loop period: 2\n  \
             part a = {part}\n}}\n"
        );
        let prog = crate::parse(&src).expect("the probe parses");
        crate::sem::check(&prog)
            .into_iter()
            .map(|d| d.code)
            .filter(|c| ["I-CYCLE", "W-PHASE-SEAM", "W-ALTERNATE", "I-INERT"].contains(c))
            .collect()
    }

    #[test]
    fn hand_written_symmetry_is_found_and_the_rest_is_silent() {
        let row = "linear(count: 6, offset: (0, 0.3, 0)) of";
        let ring = "ring(count: 6, radius: 1) of";
        let mirror = "mirror(axis: x) of";
        for (part, want) in [
            (format!("{row} {{ i: index -> cube(0.1) |> rotz(mod(i, 2) * 45°) }}"), Some("I-CYCLE")),
            (format!("{row} {{ i: index -> cube(0.1 + 0.001 * i) |> rotz(mod(i, 2) * 45°) }}"), None),
            ("map(count: 6) of { i: index -> cube(0.1) |> move((mod(i, 2), 0, 0)) }".into(), None),
            (format!("{ring} {{ i: index -> leg(phase: gait + i * 1.6 * tau / 6) }}"), Some("W-PHASE-SEAM")),
            (format!("{ring} {{ i: index -> leg(phase: gait - i * 2 * tau / 6) }}"), None),
            (format!("{row} {{ i: index -> leg(phase: gait + i * 0.7) }}"), None),
            (format!("{mirror} {{ i: index -> leg(phase: gait + i * 0.25◌) }}"), Some("W-PHASE-SEAM")),
            (format!("{mirror} {{ i: index -> leg(phase: gait + i * 180°) }}"), None),
            (format!("{mirror} {{ {row} {{ flap(lift: gait) }} }}"), Some("I-INERT")),
            (format!("{ring} [leg(phase: gait), flap(lift: gait)]"), Some("I-INERT")),
            ("chain(count: 4) of { flap() }".into(), Some("I-INERT")),
            ("ring(count: 5, radius: 1) of [cube(0.1), sphere(0.1)]".into(), Some("W-ALTERNATE")),
            ("ring(count: 6, radius: 1) of [cube(0.1), sphere(0.1)]".into(), None),
            ("linear(count: 7) along circle(1) of [cube(0.1), sphere(0.1)]".into(), Some("W-ALTERNATE")),
            ("linear(count: 7) along segment((0, 0, 0), (1, 0, 0)) of [cube(0.1), sphere(0.1)]".into(), None),
            (format!("{row} {{ flap() }}"), None),
        ] {
            assert_eq!(codes(&part), want.into_iter().collect::<Vec<_>>(), "{part}");
        }
    }

    #[test]
    fn a_number_of_turns_prints_as_python_prints_it() {
        for (x, s) in [(1.6, "1.6"), (std::f64::consts::FRAC_2_PI, "0.637"), (12.0, "12"), (123.4, "123")] {
            assert_eq!(three_digits(x), s);
        }
    }
}
