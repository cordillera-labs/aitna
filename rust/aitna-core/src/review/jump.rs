//! `W-FRAME-JUMP`: one place of the source makes frames on both sides of the limit of the frame
//! law, so what stands in them turns by up to 180° from one to the next.
//!
//! The law ([`crate::frame_law`]) has a jump at 25.8° from vertical, and no law without a jump
//! exists. An `up:` states the direction and has no jump there (DECISIONS, "The first direction
//! of a swept profile").
//!
//! # The contract
//!
//! A place is a `sweep`, a `frame` or `pivot`, or an `@` on a path, with no `up:`. A sweep of a
//! disc or a ring about its rail is no subject, because a turn of it is the same form.
//!
//! ```text
//! side(t)      =  steep when |t.z| ≥ 0.9, else flat
//! W-FRAME-JUMP ⟺  one place reads a steep and a flat direction
//!                 (1) in one model: the copies of a layout, or the callers of a `fn`
//!                 (2) or in the models of one param over its range, or over its clip
//!                 (3) or in the models of several params that move together
//! ```
//!
//! The params that move a direction are found first, by a change of all of them at once and then of
//! halves. So a model where none does costs two compiles.
//!
//! THE RANGE IS SAMPLED: both ends and [`INNER`] points between them, each moving param alone, then
//! [`JOINT`] points of the box of the params that move a direction. So a crossing between two
//! samples can stay unseen. What gives no answer is a `not_run` row: a value that does not
//! build, a param with no domain that moves a direction, and a review without the source.
//!
//! The reference has no twin: the rule compiles the program up to some hundred times.

use std::collections::BTreeMap;

use crate::frame_law::STEEP;
use crate::frame_reads::{Kind, Read};
use crate::ir::AssetIR;

use super::coverage::{geometry_channels, Motion, NotRun, Reason};
use super::{obj_name, Advisory};

const CODE: &str = "W-FRAME-JUMP";
/// The points between the ends of a range.
const INNER: usize = 3;
/// The points of the box of the params that move a direction.
const JOINT: usize = 24;
const GOLDEN: f64 = 0.618_033_988_749_894_9;

type Site = (String, u32, u32);
type Sites = BTreeMap<Site, Vec<Read>>;

fn sites(reads: Vec<Read>) -> Sites {
    let mut out = Sites::new();
    for r in reads {
        let path = r.file.as_ref().and_then(|f| f.path.as_deref()).unwrap_or("").to_string();
        out.entry((path, r.span.start, r.span.end)).or_default().push(r);
    }
    out
}

fn steep(t: [f64; 3]) -> bool {
    t[2].abs() >= STEEP
}

/// A steep read and a flat one, or `None` when each read is on one side.
fn both<'a>(a: &'a [Read], b: &'a [Read]) -> Option<(&'a Read, &'a Read)> {
    let all = || a.iter().chain(b);
    Some((all().find(|r| steep(r.t))?, all().find(|r| !steep(r.t))?))
}

fn lean(t: [f64; 3]) -> f64 {
    libm::acos(t[2].abs().min(1.0)).to_degrees()
}

/// The values to try for each param with a range, and the params that have none.
fn axes(ir: &AssetIR, motion: &Motion<'_>) -> (BTreeMap<String, Vec<f64>>, Vec<(String, f64)>) {
    let (mut out, mut open) = (BTreeMap::new(), Vec::new());
    let channels = motion.channels(ir);
    let clips = geometry_channels(ir, &channels);
    let Some(params) = ir.params.as_object() else { return (out, open) };
    for (name, p) in params {
        let Some(at) = p.get("default").and_then(|v| v.as_f64()) else { continue };
        let nums: Option<Vec<f64>> = p
            .get("domain")
            .and_then(|v| v.as_array())
            .map(|a| a.iter().filter_map(|v| v.as_f64()).collect());
        let choice = p.get("choice_labels").is_some();
        let whole = matches!(p.get("kind").and_then(|k| k.as_str()), Some("count" | "index"));
        let mut values = match nums.as_deref() {
            Some([lo, hi]) if !choice => spread(*lo, *hi, whole),
            Some(v) => v.to_vec(),
            None => Vec::new(),
        };
        if let Some(c) = clips.iter().find(|c| &c.name == name) {
            values.extend(crate::anim::sample_channel(c, 1, INNER + 2));
        }
        if values.is_empty() {
            open.push((name.clone(), at));
        } else {
            out.insert(name.clone(), values);
        }
    }
    (out, open)
}

fn spread(lo: f64, hi: f64, whole: bool) -> Vec<f64> {
    let n = INNER + 1;
    let mut v: Vec<f64> = (0..=n).map(|i| lo + (hi - lo) * i as f64 / n as f64).collect();
    if whole {
        v.iter_mut().for_each(|x| *x = x.round());
        v.dedup();
    }
    v
}

/// Does the wire of a part hold a sweep with no `up`?
fn has_sweep(geo: &serde_json::Value) -> bool {
    match geo {
        serde_json::Value::Object(o) => {
            (o.get("$").is_some_and(|k| k == "Sweep") && !o.contains_key("up")) || o.values().any(has_sweep)
        }
        serde_json::Value::Array(a) => a.iter().any(has_sweep),
        _ => false,
    }
}

/// The rows of `W-FRAME-JUMP`, and what gave no answer.
pub(super) fn jump(ir: &AssetIR, motion: Option<&Motion<'_>>) -> (Vec<Advisory>, Vec<NotRun>) {
    let row = |reason, msg: String| NotRun { code: CODE.into(), reason, msg, pairs: Vec::new() };
    let Some(m) = motion else {
        if !ir.parts.iter().any(|p| has_sweep(&p.geo)) {
            return (Vec::new(), Vec::new());
        }
        let msg = "a place that makes frames on both sides of the limit is found in the source, \
                   and this review has only the model";
        return (Vec::new(), vec![row(Reason::NoSource, msg.into())]);
    };
    let rest = match m.frame_reads(&[]) {
        Ok(r) => sites(r),
        Err(why) => return (Vec::new(), vec![row(Reason::Error, why)]),
    };
    let (mut found, mut failed) = (BTreeMap::<Site, Advisory>::new(), Vec::new());
    for (site, reads) in &rest {
        if let Some((a, b)) = both(reads, &[]) {
            let how = format!(
                "a rail that leans {:.0}° from vertical and one that leans {:.0}°",
                lean(a.t),
                lean(b.t)
            );
            found.insert(site.clone(), advisory(reads, &format!("it makes {how}")));
        }
    }
    let (ranges, open) = axes(ir, m);
    let away: Vec<(&str, f64)> = ranges
        .iter()
        .filter_map(|(n, v)| Some((n.as_str(), other(v, ir.params[n]["default"].as_f64()?)?)))
        .collect();
    let moving: Vec<&str> = movers(m, &rest, &away).into_iter().map(|(n, _)| n).collect();
    let mut all: BTreeMap<Site, Vec<Read>> = rest.clone();
    for (name, values) in ranges.iter().filter(|(n, _)| moving.contains(&n.as_str())) {
        let mut last: Option<f64> = None;
        for &v in values {
            let now = match m.frame_reads(&[(name, v)]) {
                Ok(r) => sites(r),
                Err(why) => {
                    failed.push(format!("{name} = {}: {why}", short(v)));
                    continue;
                }
            };
            for (site, reads) in &now {
                let seen = all.entry(site.clone()).or_default();
                if !found.contains_key(site) && both(seen, reads).is_some() {
                    let from = last.unwrap_or_else(|| ir.params[name]["default"].as_f64().unwrap_or(v));
                    let at = crossing(m, name, site, from, v);
                    let how = format!("the direction crosses the limit where `{name}` is about {}", short(at));
                    found.insert(site.clone(), advisory(&[&seen[..], reads].concat(), &how));
                }
                seen.extend(reads.iter().cloned());
            }
            last = Some(v);
        }
    }
    if moving.len() > 1 {
        for i in 0..JOINT {
            let at: Vec<(&str, f64)> = moving
                .iter()
                .enumerate()
                .map(|(k, n)| {
                    let v = &ranges[*n];
                    let u = ((i + 1) as f64 * (k + 1) as f64 * GOLDEN) % 1.0;
                    (*n, v[((u * v.len() as f64) as usize).min(v.len() - 1)])
                })
                .collect();
            let label = at.iter().map(|(n, v)| format!("`{n}` = {}", short(*v))).collect::<Vec<_>>();
            match m.frame_reads(&at) {
                Ok(r) => {
                    for (site, reads) in sites(r) {
                        let seen = all.entry(site.clone()).or_default();
                        if !found.contains_key(&site) && both(seen, &reads).is_some() {
                            let how = format!("the direction is past the limit at {}", label.join(", "));
                            found.insert(site, advisory(&[&seen[..], &reads].concat(), &how));
                        }
                    }
                }
                Err(why) => failed.push(format!("{}: {why}", label.join(", "))),
            }
        }
    }
    let mut not_run = Vec::new();
    if let (Some(first), false) = (failed.first(), all.is_empty()) {
        not_run.push(row(Reason::Error, format!("{} value(s) do not build. {first}", failed.len())));
    }
    let steps: Vec<(&str, f64)> =
        open.iter().map(|(n, at)| (n.as_str(), at + (at.abs() * 0.25).max(0.1))).collect();
    let loose: Vec<String> =
        movers(m, &rest, &steps).iter().map(|(n, _)| format!("`{n}`")).collect();
    if !loose.is_empty() {
        let msg = format!("{} turn(s) a rail or a frame and declare(s) no range", loose.join(", "));
        not_run.push(row(Reason::NoDomain, msg));
    }
    (found.into_values().collect(), not_run)
}

/// A value of a range away from `rest`, at no special place of it.
fn other(values: &[f64], rest: f64) -> Option<f64> {
    let (lo, hi) = (values.first()?, values.last()?);
    let at = |u: f64| lo + (hi - lo) * u;
    [at(GOLDEN), at(1.0 - GOLDEN), *lo, *hi].into_iter().find(|v| (v - rest).abs() > 1e-9)
}

/// The params of `at` that move a direction. All of them change together first, and a group that
/// moves one is split. A group that does not build is split too, and a param that does not
/// build by itself counts as moving, so that its failure is reported.
fn movers<'a>(m: &Motion<'_>, rest: &Sites, at: &[(&'a str, f64)]) -> Vec<(&'a str, f64)> {
    if at.is_empty() || m.frame_reads(at).is_ok_and(|r| !moved(rest, &sites(r))) {
        return Vec::new();
    }
    if at.len() == 1 {
        return at.to_vec();
    }
    let (a, b) = at.split_at(at.len() / 2);
    [movers(m, rest, a), movers(m, rest, b)].concat()
}

/// Does a place of `now` read another direction than at rest?
fn moved(rest: &Sites, now: &Sites) -> bool {
    now.iter().any(|(site, reads)| {
        rest.get(site).is_none_or(|r| {
            r.len() != reads.len()
                || r.iter().zip(reads).any(|(a, b)| (0..3).any(|k| (a.t[k] - b.t[k]).abs() > 1e-9))
        })
    })
}

/// The value between `a` and `b` where the sides of a place change.
fn crossing(m: &Motion<'_>, name: &str, site: &Site, a: f64, b: f64) -> f64 {
    let sides = |v: f64| -> Option<Vec<bool>> {
        let r = sites(m.frame_reads(&[(name, v)]).ok()?);
        Some(r.get(site)?.iter().map(|r| steep(r.t)).collect())
    };
    let (mut a, mut b, start) = (a, b, sides(a));
    for _ in 0..10 {
        let mid = 0.5 * (a + b);
        if sides(mid) == start { a = mid } else { b = mid }
    }
    b
}

/// Three significant digits.
fn short(v: f64) -> String {
    let digits = if v == 0.0 { 0 } else { (2 - v.abs().log10().floor() as i32).clamp(0, 6) };
    let s = format!("{v:.*}", digits as usize);
    if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').to_string() } else { s }
}

/// A direction that lies across each of `ts`, with the widest margin.
fn up_for(ts: &[Read]) -> Option<[f64; 3]> {
    let fit = |u: &[f64; 3]| {
        let n = u.iter().map(|c| c * c).sum::<f64>().sqrt();
        let along = |r: &Read| (0..3).map(|k| u[k] * r.t[k]).sum::<f64>().abs() / n;
        1.0 - ts.iter().map(along).fold(0.0, f64::max)
    };
    let mut best = ([0.0; 3], 0.015);        // 10° from each rail
    for u in [[0., 1., 0.], [1., 0., 0.], [1., 1., 0.], [1., -1., 0.], [0., 1., 1.], [1., 0., 1.], [0., -1., 1.], [-1., 0., 1.]] {
        let f = fit(&u);
        if f > best.1 + 1e-6 {
            best = (u, f);
        }
    }
    (best.1 > 0.015).then_some(best.0)
}

fn advisory(reads: &[Read], how: &str) -> Advisory {
    let r = &reads[0];
    let (src, path) = match &r.file {
        Some(f) => (&f.src[..], f.path.as_deref()),
        None => ("", None),
    };
    let text = src.get(r.span.start as usize..r.span.end as usize).unwrap_or("");
    let line = 1 + src.as_bytes().iter().take(r.span.start as usize).filter(|b| **b == b'\n').count();
    let place = path.map_or(format!("line {line}"), |p| format!("{p}:{line}"));
    let up = up_for(reads).map(|u| format!("({})", u.map(|c| c.to_string()).join(", ")));
    let call = |up: &str| match text.strip_suffix(')') {
        Some(t) => format!("`{t}, up: {up})`"),
        None => format!("`{text}` with `up: {up}`"),
    };
    let fix = match (r.kind, up) {
        (Kind::Rail, up) => format!(
            "Bind it, `let f: Frame = {text}`, and place on `frame(origin: f.origin, normal: f.normal, up: {})`",
            up.as_deref().unwrap_or("…")
        ),
        (_, Some(up)) => format!("State the direction: {}", call(&up)),
        (_, None) => format!(
            "State the direction, {}. No one direction lies across all these rails, so make it an argument",
            call("…")
        ),
    };
    let what = match r.kind {
        Kind::Sweep => "the profile of this `sweep`",
        Kind::Frame => "this frame",
        Kind::Rail => "the frame at this place of a path",
    };
    let mut parts: Vec<String> = reads.iter().filter_map(|r| r.part.as_deref().map(obj_name)).collect();
    parts.sort();
    parts.dedup();
    Advisory {
        code: CODE.into(),
        parts,
        msg: format!(
            "{place}: {what} turns with a jump, because {how}. Within 25.8° of vertical a profile stands \
             as drawn, and on a flatter rail its Y points up. {fix}"
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ast::StmtKind;

    fn review(body: &str) -> (Vec<String>, Vec<&'static str>) {
        let src = format!("t = shape {{\n{body}\n}}\n");
        let program = crate::parse(&src).unwrap();
        let StmtKind::Shape { name, body } = &program[0].kind else { unreachable!() };
        let (params, resolver) = Default::default();
        let m = Motion {
            shape: name,
            body,
            src: &src,
            source: None,
            params: &params,
            program: &program,
            base_dir: None,
            resolver: &resolver,
        };
        let (rows, not_run) = jump(&m.compile(&[]).unwrap(), Some(&m));
        (rows.into_iter().map(|a| a.msg).collect(), not_run.iter().map(|n| n.reason.word()).collect())
    }

    const TILT: &str = "param tilt: angle in 0..1 = 0.1\n";
    const RAIL: &str = "segment((0, 0, 0), (sin(tilt), 0, cos(tilt)))";

    #[test]
    fn a_param_that_crosses_the_limit_gets_its_value_and_the_line_to_write() {
        let (rows, not_run) =
            review(&format!("{TILT}part a = sweep(quad(0.2, 0.05)) along {RAIL}"));
        assert_eq!((rows.len(), not_run.len()), (1, 0));
        assert!(rows[0].starts_with("line 3: "), "{}", rows[0]);
        assert!(rows[0].contains("`tilt` is about 0.451"), "{}", rows[0]);
        assert!(rows[0].contains("`sweep(quad(0.2, 0.05), up: (0, 1, 0))`"), "{}", rows[0]);
    }

    #[test]
    fn a_stated_direction_and_a_round_profile_have_no_jump() {
        for head in ["sweep(quad(0.2, 0.05), up: (0, 1, 0))", "sweep(disc(0.1))", "sweep(circle(0.1))"] {
            let (rows, not_run) = review(&format!("{TILT}part a = {head} along {RAIL}"));
            assert!(rows.is_empty() && not_run.is_empty(), "{head}: {rows:?} {not_run:?}");
        }
    }

    #[test]
    fn the_copies_and_the_callers_of_one_line_are_compared() {
        let (rows, _) = review(
            "part a = map(count: 4) of { i: index -> sweep(quad(0.2, 0.05)) along \
             segment((i, 0, 0), (i * 1.3, 0, 1)) }",
        );
        assert!(rows[0].contains("leans 0° from vertical and one that leans 31°"), "{rows:?}");
        let (rows, _) = review(
            "fn leg(x: Scalar): Solid = sweep(quad(0.2, 0.05)) along segment((0, 0, 0), (x, 0, 1))\n\
             part a = leg(0.1)\npart b = leg(2)",
        );
        assert_eq!(rows.len(), 1);
    }

    #[test]
    fn a_frame_and_a_place_of_a_path_are_subjects_too() {
        let (rows, _) = review(&format!(
            "{TILT}let r: Path = {RAIL} |> move((1, 0, 0))\npart a = cube(0.1) |> align(r @ 0.5)\n\
             part b = cube(0.1) |> align(frame(origin: (0, 0, 0), normal: (sin(tilt), 0, cos(tilt))))"
        ));
        assert_eq!(rows.len(), 2, "{rows:?}");
    }

    #[test]
    fn two_params_that_cross_only_together_are_found() {
        let (rows, _) = review(
            "param a: angle in 0..0.3 = 0\nparam b: angle in 0..0.3 = 0\npart p = sweep(quad(0.2, 0.05)) \
             along segment((0, 0, 0), (sin(a + b), 0, cos(a + b)))",
        );
        assert!(rows.len() == 1 && rows[0].contains("past the limit at `a` = "), "{rows:?}");
    }

    #[test]
    fn what_gives_no_answer_is_a_row() {
        let open = "param tilt: angle = 0.1\n";
        let (rows, not_run) = review(&format!("{open}part a = sweep(quad(0.2, 0.05)) along {RAIL}"));
        assert_eq!((rows.len(), not_run), (0, vec!["no-domain"]));
        // a size that turns no rail needs no range
        let (_, not_run) =
            review("param w: distance = 1\npart a = sweep(quad(w, 0.05)) along segment((0, 0, 0), (0, 0, w))");
        assert!(not_run.is_empty(), "{not_run:?}");
        // the range of `n` holds a value that does not build
        let (_, not_run) = review(
            "param n: distance in 0..1 = 0.5\npart a = sweep(quad(0.2, 0.05), scale: { s -> 1 - s / (2 * n) }) \
             along segment((0, 0, 0), (n - 0.5, 0, 1))",
        );
        assert_eq!(not_run, vec!["error"]);
    }

    /// A clip moves a param that has no range.
    #[test]
    fn a_clip_is_a_range() {
        let (rows, not_run) = review(&format!(
            "param tilt: angle = 0.1\npart a = sweep(quad(0.2, 0.05)) along {RAIL}\n\
             animate tilt pingpong period: 2 over 0..1"
        ));
        assert_eq!((rows.len(), not_run.len()), (1, 0), "{rows:?} {not_run:?}");
    }
}
