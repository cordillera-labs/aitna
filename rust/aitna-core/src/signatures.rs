//! The arguments of a call: what a built-in head takes, and the E-ARG text for everything else.
//!
//! `vocab.SIGNATURES` (Python) is the one table. `signature_table.rs` is its generated twin, and
//! the functions here are the twins of `vocab.signature_error` and `vocab.fn_args_error`. The
//! checker and the evaluator both call them, so an argument that no kernel reads is never silent.

use crate::ast::{Expr, ExprKind};
use crate::signature_table::{
    ARG_HINTS, CONST_NAMES, COUNT_OPERANDS, KEEPS_THE_MESH, NAME_ALIASES, RENAMED_ARGS, RESIZES, SCALAR_FNS, NEEDS, SLOT_SORTS, VECTOR_ARGS,
    SIGNATURES, SORT_ALIASES, SORT_NAMES, TOPOLOGY_ARGS, WORD_ARGS,
};
use std::collections::{BTreeMap, BTreeSet};

/// The arguments of one built-in head (`vocab.Signature`).
pub(crate) struct Signature {
    /// Names in order; `""` has no name, a trailing `?` is optional, `"*"` repeats.
    pub operands: &'static [&'static str],
    /// Legal by name only.
    pub options: &'static [&'static str],
    /// `head(…) <word> …`
    pub clauses: &'static [&'static str],
    /// `head(…) <word> { … }`
    pub blocks: &'static [&'static str],
    /// The legal form that a message shows.
    pub form: &'static str,
    /// Sets of names that give ONE value: a call takes one name of a set.
    pub either: &'static [&'static [&'static str]],
    /// The operands (by index) and names that are a distance or a place.
    pub distances: &'static [&'static str],
}

/// The row of `head`, or `None` for a head that is not built in.
pub(crate) fn signature(head: &str) -> Option<&'static Signature> {
    SIGNATURES
        .binary_search_by_key(&head, |(h, _)| h)
        .ok()
        .map(|i| &SIGNATURES[i].1)
}

/// Does the `on` clause belong to `head` (`vocab.ON_HEADS`): a face selector, a layout, a
/// detail? Before each other `on` stands the SHAPE of a charted mark (op-sem §3.9).
pub(crate) fn owns_on(head: &str) -> bool {
    !matches!(head, "disc" | "quad" | "square" | "ngon" | "polygon" | "annulus" | "sector")
        && signature(head).is_some_and(|s| s.clauses.contains(&"on"))
}

/// The names of the operands of `head`, in order.
pub(crate) fn operand_names(head: &str) -> Vec<&'static str> {
    let ops = signature(head).map_or(&[][..], |s| s.operands);
    ops.iter().map(|o| o.trim_end_matches('?')).collect()
}

/// Does the argument `name` of the built-in `head` go into the mesh (`vocab.builds_mesh`)?
/// A head that is not built in has only its counts.
pub(crate) fn builds_mesh_named(head: &str, name: &str) -> bool {
    if (head, name) == ("material", "density") {
        return false; // a weight; `scatter(density:)` makes copies
    }
    TOPOLOGY_ARGS.contains(&name) || signature(head).is_some() && !KEEPS_THE_MESH.contains(&head)
}

/// Does the operand `i` of the built-in `head` go into the mesh (`vocab.builds_mesh`)? The
/// subject of a pipe is operand 0. An operand with no name is a shape, and not a size.
pub(crate) fn builds_mesh_operand(head: &str, i: usize) -> bool {
    if COUNT_OPERANDS.iter().any(|&(h, n)| h == head && i < n) {
        return true;
    }
    !KEEPS_THE_MESH.contains(&head)
        && signature(head)
            .and_then(|s| s.operands.get(i))
            .is_some_and(|o| !matches!(*o, "" | "*"))
}

/// Can the argument `name` of the built-in `head` move in a clip (`vocab.resizes`)?
pub(crate) fn resizes_named(head: &str, name: &str) -> bool {
    RESIZES.contains(&head) && !TOPOLOGY_ARGS.contains(&name)
}

/// Can the operand `i` of the built-in `head` move in a clip (`vocab.resizes`)?
pub(crate) fn resizes_operand(head: &str, i: usize) -> bool {
    resizes_named(head, operand_names(head).get(i).copied().unwrap_or_default())
}

/// Does `head` make other triangles when the size of its shape moves?
pub(crate) fn rebuilds(head: &str) -> bool {
    signature(head).is_some() && !KEEPS_THE_MESH.contains(&head) && !RESIZES.contains(&head)
}

/// A call without its trailing clauses: the head, the arguments, and the clause words.
pub(crate) type CallParts<'e> = (&'e Expr, &'e [Expr], &'e [(String, Expr)], Vec<&'e str>);

/// The parts of the call in `e`, or `None` when `e` is no call. A bare name is a call with no
/// arguments (`s |> hull`, `cap on s`).
pub(crate) fn call_parts(e: &Expr) -> Option<CallParts<'_>> {
    let mut words = Vec::new();
    let mut e = e;
    while let ExprKind::Clause { word, head, .. } = &e.kind {
        words.push(word.as_str());
        e = head;
    }
    match &e.kind {
        ExprKind::Call { head, pos, named } => Some((head, pos, named, words)),
        ExprKind::Name(_) => Some((e, &[], &[], words)),
        _ => None,
    }
}

fn lookup(table: &[(&str, &str, &'static str)], head: &str, word: &str) -> Option<&'static str> {
    table
        .iter()
        .find(|(h, k, _)| *h == head && *k == word)
        .map(|(_, _, v)| *v)
}

/// The E-ARG text for a word that an argument does not take, or `None` (`vocab.word_error`).
pub(crate) fn word_error(head: &str, named: &[(String, Expr)]) -> Option<String> {
    named.iter().find_map(|(k, v)| {
        let (_, _, legal) = WORD_ARGS.iter().find(|(h, a, _)| *h == head && a == k)?;
        let got = match &v.kind {
            ExprKind::Name(w) if legal.contains(&w.as_str()) => return None,
            ExprKind::Name(w) => format!("`{w}`"),
            _ => "a value".to_string(),
        };
        let words: Vec<String> = legal.iter().map(|w| format!("`{w}`")).collect();
        Some(format!("`{k}:` of `{head}` takes {}, not {got}", words.join(" or ")))
    })
    .or_else(|| unread_cells(head, named))
}

/// The `corner:` of a `sweep`.
pub(crate) enum CornerForm<'a> {
    Miter,
    Pivot,
    /// `fillet(r)`, with the node of `r`.
    Fillet(&'a Expr),
}

/// The form of the value of `corner:`, or `None` where it has none (`vocab.corner_form`).
pub(crate) fn corner_form(v: &Expr) -> Option<CornerForm<'_>> {
    match &v.kind {
        ExprKind::Name(w) if w == "miter" => Some(CornerForm::Miter),
        ExprKind::Name(w) if w == "pivot" => Some(CornerForm::Pivot),
        ExprKind::Call { head, pos, named } if named.is_empty() && pos.len() == 1 => {
            matches!(&head.kind, ExprKind::Name(h) if h == "fillet").then(|| CornerForm::Fillet(&pos[0]))
        }
        _ => None,
    }
}

/// The E-ARG text for a setting that the cells of `dist:` do not read, or `None`
/// (`vocab._unread_cells`).
fn unread_cells(head: &str, named: &[(String, Expr)]) -> Option<String> {
    let grid: &[&'static str] = match head {
        "panel" => &["rows", "cols"],
        "fracture" => &["nx", "ny", "nz"],
        _ => return None,
    };
    let organic: &[&'static str] = &crate::vocab::ORGANIC_CELLS;
    let first = |ks: &[&'static str]| ks.iter().copied().find(|k| named.iter().any(|(n, _)| n == k));
    let word = named.iter().find(|(n, _)| n == "dist").and_then(|(_, v)| match &v.kind {
        ExprKind::Name(w) => Some(w.as_str()),
        _ => None,
    });
    let dist = word.unwrap_or_else(|| crate::vocab::cell_dist(named));
    let (reads, other) = if dist == "grid" { (grid, organic) } else { (organic, grid) };
    let k = first(other)?;
    let of = if dist == "grid" { "`dist: voronoi` and `dist: poisson`" } else { "`dist: grid`" };
    let made = match word {
        None => format!(", because `{}:` asks for it", first(organic)?),
        Some(_) => String::new(),
    };
    let (last, others) = reads.split_last()?;
    let others: Vec<String> = others.iter().map(|r| format!("`{r}:`")).collect();
    Some(format!(
        "`{head}` does not read `{k}:` with `dist: {dist}`{made}. `{k}:` is a setting of {of}; \
         `dist: {dist}` reads {} and `{last}:`",
        others.join(", ")
    ))
}

fn lev(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.chars().enumerate() {
        let mut last = std::mem::replace(&mut row[0], i + 1);
        for (j, y) in b.iter().enumerate() {
            let cost = last + usize::from(x != *y);
            last = row[j + 1];
            row[j + 1] = (last + 1).min(row[j] + 1).min(cost);
        }
    }
    row[b.len()]
}

/// The legal name that `name` most likely stands for (`vocab.nearest_name`).
pub fn nearest_name<'a>(name: &str, names: &[&'a str]) -> Option<&'a str> {
    if let Some(k) = names
        .iter()
        .find(|k| k.starts_with(name) || name.starts_with(**k))
    {
        return Some(k);
    }
    let best = names.iter().copied().min_by_key(|k| lev(name, k))?;
    (lev(name, best) <= (name.chars().count() / 3).max(1)).then_some(best)
}

/// Is `name` a slip of the pen for `k`? The rule and its reasons are in `vocab._is_typo`.
fn is_typo(name: &str, k: &str) -> bool {
    let digits = |s: &str| s.chars().filter(char::is_ascii_digit).collect::<String>();
    if digits(name) != digits(k) {
        return false;
    }
    let (a, b): (Vec<char>, Vec<char>) = (name.chars().collect(), k.chars().collect());
    let n = a.len();
    let at: Vec<usize> = (0..n.min(b.len())).filter(|&i| a[i] != b[i]).collect();
    if let (true, [i, j]) = (n == b.len(), &at[..]) {
        if *j == i + 1 && a[*i] == b[*j] && a[*j] == b[*i] {
            return n >= 4;
        }
    }
    if a.first() != b.first() {
        return false;
    }
    let d = lev(name, k);
    if d == 1 && n > b.len() {
        let i = at.first().copied().unwrap_or(b.len());
        return n >= 5 && (a[i] == a[i - 1] || (i == b.len() && a[i] == 's'));
    }
    if n < 6 {
        return n == 5 && d == 1 && b.len() != n;
    }
    d <= if n >= 8 { 2 } else { 1 }
}

/// Names, and for each one "it can be called".
pub(crate) type Callable = BTreeMap<String, bool>;

/// The end of an E-NAME text: what the author most likely wanted, or "" (`vocab.name_hint`,
/// which states the order and the reasons; `tests/name_hints.json` holds both to one text).
pub(crate) fn name_hint(
    name: &str,
    call: bool,
    scope: &Callable,
    modules: &BTreeMap<String, Callable>,
    elsewhere: bool,
    operands: Option<[&str; 2]>,
    library: &BTreeMap<String, Callable>,
) -> String {
    if name == "e" {
        return " — Euler's constant is `euler` / `ℯ` (bare `e` is a free author name; declare it \
                if you meant a variable)"
            .into();
    }
    let alias = NAME_ALIASES.iter().find(|(k, _)| call && *k == name);
    if let Some((_, new)) = alias {
        // a boolean has a call form and a sign
        if !new.ends_with(" b`") {
            return format!(" — did you mean {new}?");
        }
        let [a, b] = operands.unwrap_or(["a", "b"]);
        let new = new
            .replace("(a, b)", &format!("({a}, {b})"))
            .replace("`a ", &format!("`{a} "))
            .replace(" b`", &format!(" {b}`"));
        return format!(" — write {new}");
    }
    // the parser lowers these call heads, so they have no signature row
    const BOOLS: [&str; 3] = ["union", "difference", "intersect"];
    if signature(name).is_some() || SCALAR_FNS.contains(&name) || BOOLS.contains(&name) {
        return if call { String::new() } else { format!(" — `{name}` is a function: write `{name}(…)`") };
    }
    let owners: Vec<&String> =
        modules.iter().filter(|(_, m)| m.contains_key(name)).map(|(a, _)| a).collect();
    if !owners.is_empty() {
        let list = |f: &dyn Fn(&String) -> String, by: &str| {
            owners.iter().map(|m| f(m)).collect::<Vec<_>>().join(by)
        };
        return format!(
            " — `{name}` is in {}; write {}",
            list(&|m| format!("`{m}`"), " and "),
            list(&|m| format!("`{m}.{name}`"), " or ")
        );
    }
    if elsewhere {
        return String::new();
    }
    let shelf: Vec<String> = library
        .iter()
        .filter(|(_, exports)| exports.contains_key(name))
        .map(|(m, _)| format!("`import std \"{m}\"` and `{m}.{name}`"))
        .collect();
    if !shelf.is_empty() {
        return format!(" — `{name}` is in the standard library; write {}", shelf.join(" or "));
    }
    let mine = |m: &Callable| -> Vec<String> {
        m.iter().filter(|(k, f)| **f == call && is_typo(name, k)).map(|(k, _)| k.clone()).collect()
    };
    let mut near: BTreeSet<String> = mine(scope).iter().map(|k| format!("`{k}`")).collect();
    let built_in: Vec<&str> = if call {
        SIGNATURES.iter().map(|(h, _)| *h).chain(SCALAR_FNS.iter().chain(&BOOLS).copied()).collect()
    } else {
        CONST_NAMES.to_vec()
    };
    near.extend(built_in.iter().filter(|k| is_typo(name, k)).map(|k| format!("`{k}`")));
    if call {
        let letters = |s: &str| {
            let mut c: Vec<char> = s.chars().collect();
            c.sort_unstable();
            c
        };
        near.extend(
            NAME_ALIASES
                .iter()
                .filter(|(k, _)| is_typo(name, k))
                .filter(|(k, _)| k.len() != name.len() || letters(k) == letters(name))
                .map(|(_, new)| new.to_string()),
        );
    }
    for (alias, m) in modules {
        near.extend(mine(m).iter().map(|k| format!("`{alias}.{k}`")));
    }
    match near.pop_first() {
        Some(one) if near.is_empty() => format!(" — did you mean {one}?"),
        _ => String::new(),
    }
}

fn ticked(names: &[&str], end: &str) -> String {
    let all: Vec<String> = names.iter().map(|n| format!("`{n}{end}`")).collect();
    all.join(", ")
}

/// The E-ARG text for a call that its signature does not allow, or `None`. `npos` counts the
/// positional operands, with the subject of a pipe (`vocab.signature_error`).
pub(crate) fn signature_error(
    head: &str,
    npos: usize,
    named: &[(String, Expr)],
    words: &[&str],
) -> Option<String> {
    let sig = signature(head)?;
    let names = operand_names(head);
    let mut legal: Vec<&str> = names
        .iter()
        .copied()
        .filter(|o| !matches!(*o, "" | "*"))
        .collect();
    legal.extend(sig.options);
    for (k, _) in named {
        if legal.contains(&k.as_str()) {
            continue;
        }
        if let Some(new) = lookup(RENAMED_ARGS, head, k) {
            return Some(format!("`{k}` is spelled `{new}`"));
        }
        let hint = match (lookup(ARG_HINTS, head, k), nearest_name(k, &legal)) {
            (Some(h), _) => format!("; {h}."),
            (None, Some(near)) => format!("; did you mean `{near}:`?"),
            (None, None) => ".".to_string(),
        };
        let takes = if legal.is_empty() {
            "It takes no named argument.".to_string()
        } else {
            format!("It takes {}.", ticked(&legal, ":"))
        };
        return Some(format!("`{head}` has no argument `{k}:`{hint} {takes}"));
    }
    for word in words {
        if !sig.clauses.contains(word) && !sig.blocks.contains(word) {
            let hint = lookup(ARG_HINTS, head, word)
                .map_or_else(|| format!("its form is {}", sig.form), str::to_string);
            return Some(format!("`{head}` takes no `{word}` clause; {hint}"));
        }
    }
    let has = |o: &str| named.iter().any(|(k, _)| k == o);
    if let Some(o) = names.iter().take(npos).find(|o| !o.is_empty() && has(o)) {
        return Some(format!("`{head}` has `{o}` twice, by position and by name"));
    }
    for group in sig.either {
        let given = |k: &&&str| has(k) || names.iter().take(npos).any(|o| o == *k);
        let both: Vec<&&str> = group.iter().filter(given).collect();
        if let [a, b, ..] = both[..] {
            return Some(format!("`{head}` takes `{a}:` or `{b}:`, not both"));
        }
    }
    let n = npos
        + named
            .iter()
            .filter(|(k, _)| names.contains(&k.as_str()))
            .count();
    let mut lo = sig
        .operands
        .iter()
        .filter(|o| **o != "*" && !o.ends_with('?'))
        .count();
    let mut hi = if sig.operands.contains(&"*") {
        usize::MAX
    } else {
        sig.operands.len()
    };
    if matches!(head, "faces" | "edges") && words.contains(&"from") {
        (lo, hi) = (0, 0); // `faces from s`: the clause holds the solid
    }
    if n >= lo && n <= hi && !(head == "point" && n == 2) {
        return None;
    }
    let got = if sig.form.contains("|>") {
        format!("{} after the subject", n as isize - 1)
    } else {
        format!("{n} operands")
    };
    Some(format!("`{head}` takes {} (got {got})", sig.form))
}

/// The E-ARG text for the argument order of a shader (`vocab.SMOOTHSTEP_ORDER`).
pub(crate) const SMOOTHSTEP_ORDER: &str = "smoothstep takes the value FIRST and then two numbers — \
    `smoothstep(x, lo, hi)`; here the value is a literal and a bound is not (a shader puts the edges \
    first)";

/// What `scale:` and `twist:` of a `sweep` take (`vocab.rail_fn_error`).
pub(crate) fn rail_fn_error(name: &str) -> String {
    let gives = if name == "scale" { "a factor, or a pair for X and Y" } else { "an angle" };
    format!(
        "`{name}:` of `sweep` is a function of the position on the rail, from 0 to 1, that gives \
         {gives}: `{name}: {{ s -> … }}`"
    )
}

/// The E-ARG text for a call without a thing that `NEEDS` lists, or `None`. `words` holds its
/// clauses and its blocks (`vocab.needs_error`).
pub(crate) fn needs_error(
    head: &str,
    npos: usize,
    named: &[(String, Expr)],
    words: &[&str],
) -> Option<String> {
    let given = |w: &str| {
        w.is_empty()
            || w.strip_prefix('#').is_some_and(|i| i.parse().is_ok_and(|i: usize| i < npos))
            || words.contains(&w)
            || named.iter().any(|(k, _)| k == w)
    };
    let missing = |r: &&(&str, &str, &[&str], &str)| {
        r.0 == head && given(r.1) && !r.2.iter().any(|w| given(w))
    };
    let (_, _, _, text) = NEEDS.iter().find(missing)?;
    Some(format!("`{head}` needs {text}. Its form is {}", signature(head)?.form))
}

/// The rows of `VECTOR_ARGS` for a call with `npos` operands and the clauses `words`
/// (`vocab.vector_args`).
pub(crate) fn vector_args<'a>(
    head: &'a str,
    npos: usize,
    words: &[&str],
) -> impl Iterator<Item = (usize, &'static str)> + 'a {
    let lengths = matches!(head, "linear" | "ring" | "radial" | "grid")
        && words.iter().any(|w| matches!(*w, "on" | "along"));
    let none = head == "point" && npos > 1 || lengths;
    VECTOR_ARGS.iter().filter(move |r| r.0 == head && !none).map(|r| (r.1, r.2))
}

/// A value of `sort` in a message (`vocab.sort_noun`).
/// The E-SORT text for `length` of a value that is no path (`vocab.length_error`).
pub(crate) fn length_error(sort: &str, is_list: bool) -> String {
    if is_list {
        return "`length` is the arc length of ONE path, and it does not count the items of a list".into();
    }
    match sort {
        "Group" => "`length` is the arc length of ONE path, and this is a group. For one edge of a solid, name \
                    its two faces: `length((∂ top) ∩ (∂ front))`"
            .into(),
        "Solid" | "Surface" => {
            let rim = if sort == "Surface" { " its rim, `length(∂ s)`, or" } else { "" };
            format!(
                "`length` is the arc length of a path, and this is {}. Measure{rim} one edge of a solid: \
                 `length((∂ top) ∩ (∂ front))`",
                sort_noun(sort)
            )
        }
        "Axis" => "`length` is the arc length of a path, and an axis has no ends. Write `length(path(a))`".into(),
        _ => format!("`length` is the arc length of a path, and this is {}", sort_noun(sort)),
    }
}

pub(crate) fn sort_noun(sort: &str) -> String {
    if crate::types::is_numeric(sort) { "a number".into() } else { format!("a {sort}") }
}

/// The E-SORT text for a `part` whose value is no geometry (`vocab.part_error`). A Path and a
/// FrameSet have warnings of their own, and an unknown sort passes.
pub(crate) fn part_error(name: &str, ty: &crate::types::Type, is_list: bool) -> Option<String> {
    if is_list {
        return Some(format!("part '{name}' is a list, and a part is geometry: write `group([…])`"));
    }
    let (mut ty, mut group) = (ty, "");
    while let ("Group", Some(e)) = (ty.sort.as_str(), &ty.elem) {
        (ty, group) = (e, "a group with ");
    }
    let noun = match ty.sort.as_str() {
        "Any" | "Empty" | "Solid" | "Surface" | "Path" | "FrameSet" | "Group" => return None,
        "Vec" => "a vector".to_string(),
        "Bool" => "a truth value".to_string(),
        "String" => "a text".to_string(),
        "Point" | "Frame" => "a place".to_string(),
        "Axis" => "an axis".to_string(),
        "Ease" => "an easing".to_string(),
        s => sort_noun(s),
    };
    let place = matches!(ty.sort.as_str(), "Point" | "Frame" | "Axis") && group.is_empty();
    let word = if place { "anchor" } else { "let" };
    Some(format!(
        "part '{name}' is {group}{noun}, and a part is geometry; write `{word} {name} = …`"
    ))
}

/// The family of a sort for [`slot_sort_error`] (`vocab._FAMILIES`).
fn sort_family(sort: &str) -> &'static str {
    match sort {
        "Vec" => "triple",
        "Point" | "Frame" | "FrameSet" => "vector",
        "Solid" => "solid",
        "Surface" | "Path" => "shape",
        "Material" | "Texture" => "paint",
        s if crate::types::is_numeric(s) => "number",
        _ => "",
    }
}

/// The rows of `SLOT_SORTS` for one head.
pub(crate) fn slot_sorts(head: &str) -> impl Iterator<Item = (&'static str, char)> + '_ {
    SLOT_SORTS.iter().filter(move |r| r.0 == head).map(|r| (r.1, r.2))
}

/// The E-SORT text for a value of `sort` in the argument `slot` of a head, or `None` when
/// `SLOT_SORTS` accepts it (`vocab.slot_sort_error`).
pub(crate) fn slot_sort_error(head: &str, slot: &str, kind: char, sort: &str) -> Option<String> {
    let (wanted, refused): (&str, &[&str]) = match kind {
        'n' => ("a number", &["vector", "triple", "shape", "solid", "paint"]),
        'v' => ("a vector (x, y, z)", &["shape", "solid", "paint"]),
        'w' => ("a number or a vector", &["shape", "solid", "paint"]),
        's' => ("a shape", &["number", "vector", "triple", "paint"]),
        'g' => ("a list of shapes or points", &["number", "paint"]),
        'r' => ("a path", &["number", "vector", "triple", "solid", "paint"]),
        'l' => ("a list of points", &["number", "shape", "solid", "paint"]),
        'f' => ("a `plane(…)`, a frame or an axis", &["number", "triple", "solid", "paint"]),
        _ => ("a shape or a frame", &["paint"]),
    };
    if !refused.contains(&sort_family(sort)) {
        return None;
    }
    let what = match slot {
        "of" | "on" | "along" => format!("`{slot}`"),
        s if s.starts_with(|c: char| c.is_ascii_digit()) => "this argument".to_string(),
        s => format!("`{s}:`"),
    };
    Some(format!("{what} of `{head}` is {wanted}, got {}", sort_noun(sort)))
}

/// The E-SORT text for `value @ coordinate` (`vocab.at_base_error`).
pub(crate) fn at_base_error(noun: &str) -> String {
    format!(
        "`@` with a coordinate needs a Surface or a Path before it, and this is {noun}. For a \
         face of a solid write `(planar(normal: (0, 0, 1)) on s) @ (u, v)`"
    )
}

/// The E-SORT text for a coordinate of `@` that a value of the sort `base` cannot read
/// (`vocab.at_coord_error`).
pub(crate) fn at_coord_error(base: &str, coord: &str) -> Option<String> {
    let family = sort_family(coord);
    let shape = matches!(family, "shape" | "solid" | "paint");
    match base {
        "Path" if shape || matches!(family, "vector" | "triple") => {
            Some(format!("a place on a Path is one number, `p @ 0.5`, got {}", sort_noun(coord)))
        }
        "Surface" if shape || family == "number" || coord == "Frame" => {
            Some(format!("a place on a Surface is a pair, `s @ (0.5, 0.5)`, got {}", sort_noun(coord)))
        }
        _ => None,
    }
}

/// The E-CALL text for `x |> unit` (`vocab.piped_shape_error`).
pub(crate) fn piped_shape_error(name: &str) -> String {
    format!("`|>` makes no instance of a shape: write `{name}(…)` with the value as an argument")
}

/// `vocab.INSET_SIZE`: one number for the `size:` of an `inset`.
pub(crate) const INSET_SIZE: &str = "the `size:` of `inset` is a width and a height on the face, got \
    one number: write `size: (0.4, 0.4)`";

/// The axis of a `mirror` that is no axis word (`vocab.MIRROR_AXIS`).
pub(crate) const MIRROR_AXIS: &str = "the axis of `mirror` is the word `x`, `y` or `z`. For another \
     plane write `mirror(normal: (1, 1, 0)) of { … }`";

/// The E-SORT text for one number where a vector goes: the argument `what` of a head, or `""`
/// in a build (`vocab.number_for_vector`).
pub(crate) fn number_for_vector(what: &str) -> String {
    let what = if what.is_empty() { "this argument" } else { what };
    format!(
        "{what} is a vector (x, y, z), got one number, which has no direction: write \
         `(0, 0, 1)`, for example"
    )
}

/// The arguments that take a whole number, a count or a seed: `(name, positional slot)` (`vocab.WHOLE_ARGS`).
pub(crate) fn whole_args(head: &str) -> &'static [(&'static str, Option<usize>)] {
    match head {
        "linear" | "ring" | "radial" | "map" | "chain" => &[("count", Some(0))],
        "scatter" => &[("count", None), ("seed", None)],
        "grid" => &[("rows", Some(0)), ("cols", Some(1))],
        "panel" => &[("rows", None), ("cols", None), ("count", None), ("seed", None)],
        "fracture" => &[("count", None), ("nx", None), ("ny", None), ("nz", None), ("seed", None)],
        "bevel" => &[("segments", None), ("cuts", None)],
        "prism" | "ngon" => &[("sides", Some(0))],
        "steps" => &[("", Some(0))],
        _ => &[],
    }
}

/// The first words of the two texts below, for the argument `name` of `head` (`vocab.whole_slot`).
pub(crate) fn whole_slot(head: &str, name: &str) -> String {
    let said = if name.is_empty() { format!("`{head}`") } else { format!("the `{name}:` of `{head}`") };
    format!("{said} takes a whole number")
}

/// The E-ARG text for the constant `v` that is no whole number of 0 or more, where `said`
/// expects a count (`vocab.not_whole`).
pub(crate) fn not_whole(said: &str, v: f64) -> Option<String> {
    if v <= -1e-9 {
        return Some(format!("{said} of 0 or more, and this is {}", short(v)));
    }
    if v >= 1e15 || (v - v.round_ties_even()).abs() <= 1e-9 * v.max(1.0) {
        return None;
    }
    let low = v.floor() as i64;
    Some(format!("{said}, and this is {}: write {low} or {}", short(v), low + 1))
}

/// The whole number of a build for a count of the value `v`, or the E-ARG text when it has a
/// fraction (`vocab.built_fraction`). The checker does not see each one: the element of a list
/// has no declared sort.
pub(crate) fn built_count(head: &str, name: &str, v: f64) -> Result<i64, String> {
    let near = v.round_ties_even();
    if v.is_finite() && v.abs() < 1e15 && (v - near).abs() > 1e-9 * v.abs().max(1.0) {
        let (slot, v) = (whole_slot(head, name), short(v));
        return Err(format!("E-ARG: {slot}, and its value is {v}: write `floor(…)` or `ceil(…)`"));
    }
    Ok(near as i64)
}

/// A number whose declaration does not say if it is whole.
pub(crate) enum Loose {
    Param(String),
    Fn(String),
}

/// The E-ARG text for the expression `shown`, which can have a fraction, where `said` expects a
/// count (`vocab.maybe_fraction`).
pub(crate) fn maybe_fraction(said: &str, shown: Option<String>, loose: Option<Loose>) -> String {
    let shown = shown.filter(|s| s.chars().count() <= 40);
    let this = shown.as_ref().map_or("this".to_string(), |s| format!("`{s}`"));
    let x = shown.as_deref().unwrap_or("…");
    let repair = match loose {
        None => format!("write `floor({x})` or `ceil({x})`"),
        Some(Loose::Param(p)) => format!("declare `{p}: count` or `{p}: index`, or write `floor({x})`"),
        Some(Loose::Fn(f)) => format!("let the fn `{f}` give a `count`, or write `floor({x})`"),
    };
    format!("{said}, and {this} can have a fraction: {repair}")
}

fn short(x: f64) -> String {
    let s = format!("{x:.4}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// The end of a W-RANGE text for an angle: a whole number is most likely meant in degrees
/// (`vocab.degrees_repair`).
pub(crate) fn degrees_repair(v: f64) -> String {
    if v.fract() == 0.0 {
        format!("; for degrees write `{}°`", short(v))
    } else {
        String::new()
    }
}

/// The W-RANGE text for a plain number `v` beyond one turn, where an angle goes, or `None`
/// (`vocab.angle_in_degrees`).
pub(crate) fn angle_in_degrees(what: &str, v: f64) -> Option<String> {
    let tau = std::f64::consts::TAU;
    let (n, turns) = (short(v), short(v / tau));
    (v.abs() > tau + 1e-9).then(|| {
        format!(
            "{what} reads radians, and {n} is {turns} turns. For degrees write `{n}°`. \
             For the turns write `{turns}◌`"
        )
    })
}

/// The heads that take ONE list or its values one by one (`vocab.LONE_LIST`).
pub(crate) const LONE_LIST: &[&str] = &["stops"];

/// The E-ARG text for a head of [`LONE_LIST`] with a list and one more operand.
pub(crate) fn lone_list_error(head: &str) -> String {
    format!("`{head}` takes ONE list, or its values one by one: put every value in the list")
}

/// The E-ARG text for a `bevel` or `round` with a size by position and by name.
pub(crate) fn two_sizes(head: &str) -> String {
    format!("`{head}` has two sizes: give it by position or as `radius:`, not both")
}

/// The E-ARG text for the first operand of a `strut`, or `None` for the word `box` or `cyl`. The
/// word is read as it is written: a call or a name of a call is no profile (`vocab.strut_error`).
pub(crate) fn strut_error(profile: &Expr) -> Option<String> {
    let shown = match &profile.kind {
        ExprKind::Name(id) if id == "box" || id == "cyl" => return None,
        ExprKind::Name(id) => format!("`{id}`"),
        ExprKind::Call { head, .. } => match &head.kind {
            ExprKind::Name(h) => format!("`{h}(…)`"),
            _ => "a value".to_string(),
        },
        _ => "a value".to_string(),
    };
    Some(format!(
        "`strut` takes the word `box` or `cyl` and a thickness, not {shown}: write \
         `strut(cyl, <thickness>)`"
    ))
}

/// The operand of `connect(…) with` that is no `strut(…)` (`vocab.WITH_STRUT`).
pub(crate) const WITH_STRUT: &str = "`connect(a, b) with` takes `strut(box, t)` or `strut(cyl, t)`";

/// The E-SORT text for operand `nth` (0 or 1) of `connect`, when it is `got` and no FrameSet
/// (`vocab.connect_error`).
pub(crate) fn connect_error(nth: usize, got: &str) -> String {
    let nth = ["first", "second"][nth];
    format!(
        "`connect(a, b)` joins the frames of two FrameSets, such as `ring(count: 6, radius: 1)`; \
         got {got} as the {nth} operand. For one bar between two points write \
         `sweep(disc(0.05)) along segment(p, q)`"
    )
}

/// The E-BIND text for the second declaration of `name` in one `place` ("file", "shape" or
/// "block"); `first` is the kind of the first one (`vocab.twice_msg`).
pub(crate) fn twice_msg(kind: &str, name: &str, first: &str, place: &str) -> String {
    let one = if kind == "part" && first == "part" {
        format!(", or write one part: `part {name} = a ∪ b`")
    } else {
        String::new()
    };
    format!(
        "{kind} '{name}': this {place} already has a {first} with the name '{name}', so nobody can \
         say which one a later `{name}` is. Give one of the two another name{one}"
    )
}

/// The E-ANIM text for a second `animate` line that moves `channel` in one clip, or outside the
/// clips; the first is on `line`. `name` is what the second one writes (`vocab.second_animate`).
pub(crate) fn second_animate(name: &str, channel: &str, line: Option<i64>) -> String {
    let dof = if name == channel { String::new() } else { format!(" (`{name}` is its DOF)") };
    let at = line.map_or_else(String::new, |n| format!(", on line {n}"));
    format!(
        "animate '{name}' — `{channel}`{dof} has an `animate` already{at}. The two would \
         play together: remove one of them, or put each in its own `clip`"
    )
}

/// The E-SORT text for `double_sided` of the sort `got`, which is no Surface
/// (`vocab.two_sides_error`).
pub(crate) fn two_sides_error(got: &str) -> String {
    let repair = match got {
        "Solid" => "A solid shows its outside from each direction, so remove `double_sided`, or write it before `thicken`",
        "Path" => "Make a surface of it first: `fill(p) |> double_sided`",
        _ => "Write it on a surface: `quad(1, 1) |> double_sided`",
    };
    format!("`double_sided` shows both sides of a Surface, got {got}. {repair}")
}

/// The E-SORT text for a prefix `-` on the sort `got`, which has no multiplication by a
/// number: `-x` is `x * -1` (`vocab.minus_error`).
pub(crate) fn minus_error(got: &str) -> String {
    let repair = match got {
        "Solid" | "Surface" | "Group" => "; to cut it away write `a ∖ b`",
        "Frame" => "; for the direction of a frame `f` write `-f.normal`",
        _ => "",
    };
    format!("`-x` is `x * -1`: x is a number, a vector, a range or a texture, not {got}{repair}")
}

/// The E-SORT text for the axis of `rotate`, when it is no vector and no Frame. `got` is the
/// sort, or the word `x`, `y` or `z` (`vocab.rotate_axis_error`).
pub(crate) fn rotate_axis_error(got: &str) -> String {
    let vec = match got {
        "x" => "1, 0, 0",
        "y" => "0, 1, 0",
        "z" => "0, 0, 1",
        _ => {
            return format!(
                "the axis of `rotate` is a vector or a Frame, got {got}: write \
                 `rotate(angle, (0, 0, 1))`"
            )
        }
    };
    format!(
        "the axis of `rotate` is a vector or a Frame, and `{got}` is only a word here: write \
         `rot{got}(angle)` or `rotate(angle, ({vec}))`"
    )
}

/// The E-ARG text for the arguments of a `linear` that do not fit its place
/// (`vocab.along_error`): the argument names, and which clauses it has.
pub(crate) fn along_error(named: &[(String, Expr)], along: bool, on: bool) -> Option<String> {
    let first = |ks: &[&'static str]| ks.iter().copied().find(|k| named.iter().any(|(n, _)| n == k));
    if !along {
        return first(&["up", "roll"]).map(|k| {
            format!(
                "`{k}:` turns the copies of a row on a path: `linear(count: 9, {k}: …) along path \
                 of {{ … }}`"
            )
        });
    }
    if on {
        return Some("`linear` follows a path (`along`) or lies on a face (`on`), not both".into());
    }
    if let Some(k) = first(&["at", "gap", "spread", "facing"]) {
        return Some(format!(
            "`linear … along` does not read `{k}:`. `count:` copies fill the path, or `offset:` \
             gives the distance between two copies along it"
        ));
    }
    (first(&["up"]).is_some() && first(&["roll"]).is_some()).then(|| {
        "`up:` gives the whole turn of a copy about the path, so `roll:` beside it has no meaning. \
         Use one of them"
            .into()
    })
}

/// The (name, value) pairs of the spacing arguments of a `linear` or a `grid`
/// (`vocab.spacing_args`), in the order that the builds read them. A step with no name has the
/// name of its place.
pub(crate) fn spacing_args<'a>(head: &str, pos: &'a [Expr], named: &'a [(String, Expr)]) -> Vec<(&'static str, &'a Expr)> {
    let (names, slot): (&[&'static str], usize) = match head {
        "linear" => (&["offset", "gap", "spread"], 1),
        "grid" => (&["gap", "spread"], 2),
        _ => return Vec::new(),
    };
    let placed = pos.get(slot).map(|e| (names[0], e));
    let by_name = |k: &&'static str| named.iter().find(|(n, _)| n == k).map(|(_, e)| (*k, e));
    placed.into_iter().chain(names.iter().filter_map(by_name)).collect()
}

/// The form of a spacing argument, for [`spacing_error`].
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Spacing {
    /// `a..b`
    Range,
    /// `(a, b)`
    Vector,
    /// a vector with a vector in it
    Nested,
    /// a vector with a range in it
    Ranges,
    Other,
}

/// The E-ARG text for the spacing of a `linear` or a `grid` (`vocab.spacing_error`). `on`: it
/// lies on a face.
pub(crate) fn spacing_error(head: &str, on: bool, given: &[(&str, Spacing)]) -> Option<String> {
    if let (true, [(a, _), (b, _), ..]) = (on, given) {
        let both = if a == b { format!("`{a}:` two times") } else { format!("`{a}:` and `{b}:`") };
        return Some(format!("a `{head}` on a face has one spacing, and this one has {both}. Keep one of them"));
    }
    let (k, form) = *given.first()?;
    Some(match (head, on, form) {
        ("linear", true, Spacing::Vector) => format!(
            "a row on a face has one step, so its `{k}:` takes no vector. Write the step alone, \
             `{k}: 0.2`, or the band that the row fills, `{k}: 0.1..0.9`. `at: (u, v)` moves the \
             row off the middle"
        ),
        ("grid", false, Spacing::Range | Spacing::Ranges) => format!(
            "a range fills a face, and a `grid` in free space has none. Write the two steps: \
             `{k}: (0.1, 0.2)`"
        ),
        ("grid", true, Spacing::Range) => format!(
            "a `grid` has two directions, so its `{k}:` takes a range for each: \
             `{k}: (0.1..0.9, 0.2..0.8)`"
        ),
        ("grid", _, Spacing::Nested) => {
            format!("the band of one direction is a range `a..b`: `{k}: (0.1..0.9, 0.2..0.8)`")
        }
        _ => return None,
    })
}

/// `vocab.BENT_GRID`.
pub(crate) const BENT_GRID: &str = "E-CAP: this ribbon bends in its own plane, so its lines have \
    different lengths, and the columns of a `grid` cannot all have the step of one `gap:`. Write a grid \
    for each line, `grid(rows: 5, cols: 1, gap: (0, 0.2), at: (0.25, 0.5)) on …`, or write fractions, \
    `spread: (0.1..0.9, 0.2..0.8)` (§3.8)";

/// `vocab.BENT_RING`.
pub(crate) const BENT_RING: &str = "E-CAP: this ribbon bends in its own plane, so its lines have \
    different lengths, and a circle of one `radius:` is no circle on it. Write the copies in free \
    space, `radial(count: 6, radius: 0.2) of { … }`, and move them, or put a row on the ribbon, \
    `grid(rows: 6, cols: 1, gap: (0, 0.2)) on …` (§3.8)";

/// `vocab.NO_LINE`.
pub(crate) const NO_LINE: &str = "E-CAP: the row lies at the centre of the bend of its ribbon, \
    where the line has no length, so it has no step. Move it with `at: (u, v)` (§3.8)";

/// `vocab.ALONG_OFFSET`.
pub(crate) const ALONG_OFFSET: &str = "the `offset:` of a row on a path is ONE distance along the \
    path: `linear(count: 9, offset: 0.05) along path of { … }`";

/// The heads that build copies of their `of` body (`vocab.OF_HEADS`).
pub(crate) const OF_HEADS: &[&str] =
    &["grid", "linear", "ring", "radial", "place", "map", "mirror", "chain"];

/// The E-ARG text for an `of` that is no block and no written list (`vocab.of_error`). `is_list`
/// says that the operand is a list or the name of one.
pub(crate) fn of_error(head: &str, said: &str, is_list: bool) -> String {
    if is_list && !matches!(head, "map" | "chain") {
        return format!(
            "`{head}(…) of {said}`: write the list itself, `of [a, b]`. The name of a list builds \
             no copy (§3.7)"
        );
    }
    if is_list {
        return format!(
            "`{head}(…) of [a, b]`: `{head}` takes a block, `of {{ i: index -> … }}`. To cycle \
             through a list, use `place`, `grid` or `linear` (§3.7)"
        );
    }
    let also = if matches!(head, "map" | "chain") { "" } else { ", or a list, `of [a, b]`" };
    format!(
        "`{head}(…) of {said}`: `of` takes a block, `of {{ {said} }}`{also}. A name or a call alone \
         builds no copy (§3.7)"
    )
}

/// `vocab.NO_SIZE`.
pub(crate) const NO_SIZE: &str =
    "a number of things has no size. Multiply it by the size of one, ";

/// The arguments of the built-in `head` that are a distance or a place (`vocab.distance_slots`).
/// On a face (`on_face`) the `at:` of a layout is a fraction.
pub(crate) fn distance_slots(head: &str, on_face: bool) -> impl Iterator<Item = &'static str> {
    let fraction = on_face && crate::vocab::STAMP_HEADS.contains(&head);
    let d = signature(head).map_or(&[][..], |s| s.distances);
    d.iter().copied().filter(move |k| !(fraction && *k == "at"))
}

/// The E-SORT text for a count in a distance slot of a built-in head (`vocab.count_slot_error`).
pub(crate) fn count_slot_error(head: &str, slot: &str, vector: bool) -> String {
    let name = match slot.parse::<usize>() {
        Ok(i) => operand_names(head).get(i).copied().unwrap_or(""),
        Err(_) => slot,
    };
    let slot = if name.is_empty() { String::new() } else { format!(" for `{name}:`") };
    let (what, repair) = if vector {
        ("this vector has a count in it", "`(0.2 * n, 0, 0)`")
    } else {
        ("this argument is a count", "`0.2 * n`")
    };
    format!("`{head}` needs a distance{slot}, and {what}: {NO_SIZE}{repair} (§16.1)")
}

/// The E-SORT text for an annotation that is no sort, or `None` (`vocab.sort_name_error`).
pub(crate) fn sort_name_error(ann: &str) -> Option<String> {
    let low = ann.to_ascii_lowercase();
    let known = |n: &&&str| n.eq_ignore_ascii_case(ann);
    if SORT_NAMES.iter().any(|n| known(&n)) || matches!(low.as_str(), "" | "float" | "int" | "choice" | "any") {
        return None;
    }
    let lower: Vec<String> = SORT_NAMES.iter().map(|n| n.to_ascii_lowercase()).collect();
    let names: Vec<&str> = lower.iter().map(String::as_str).collect();
    let alias = SORT_ALIASES.iter().find(|(k, _)| *k == low).map(|(_, v)| *v);
    let near = alias.or_else(|| {
        let near = nearest_name(&low, &names)?;
        names.iter().position(|n| *n == near).map(|i| SORT_NAMES[i])
    });
    Some(match near {
        Some(near) => format!("there is no sort `{ann}`; did you mean `{near}`? (§16.1)"),
        None => {
            let all: Vec<String> = SORT_NAMES.iter().map(|n| format!("`{n}`")).collect();
            format!("there is no sort `{ann}`. The sorts are {} (§16.1)", all.join(", "))
        }
    })
}

/// The E-SORT text for a `fn` whose body does not fit its result, or `None`
/// (`vocab.result_sort_error`). Six sorts of geometry are compared, as in a `let`. A number for a number is a conversion that the author declares.
pub(crate) fn result_sort_error(name: &str, ret: &str, sort: &str) -> Option<String> {
    let six = ["Solid", "Surface", "Path", "Frame", "FrameSet", "Group"];
    let exact = six.iter().find(|s| s.eq_ignore_ascii_case(ret));
    let shape = six.contains(&sort) || matches!(sort, "Point" | "Axis");
    if let Some(exact) = exact.filter(|e| shape && **e != sort) {
        return Some(format!(
            "fn `{name}` gives a {exact} by its `: {ret}`, and its body is a {sort} (§16.1)"
        ));
    }
    let (said, legal) = family(ret, sort)?;
    if legal || matches!(sort, "Any" | "Empty") {
        return None;
    }
    let body = match crate::types::is_numeric(sort) {
        true => "one number".to_string(),
        false => format!("a {sort}"),
    };
    Some(format!("fn `{name}` gives {said} by its `: {ret}`, and its body is {body} (§16.1)"))
}

/// The E-CONSTR text for a constant `x` for which `head` has no value, or `None`
/// (`vocab.domain_error`). `/` and `mod` give the divisor.
pub(crate) fn domain_error(head: &str, x: f64) -> Option<String> {
    let v = short(x);
    match head {
        "sqrt" if x < 0.0 => Some(format!("`sqrt({v})` has no value: `sqrt` takes 0 or more (§3.3)")),
        "asin" | "acos" if x.abs() > 1.0 => {
            Some(format!("`{head}({v})` has no value: `{head}` takes -1 to 1 (§3.3)"))
        }
        "/" | "mod" if x == 0.0 => Some(format!("`{head}` with the divisor 0 has no value (§3.3)")),
        _ => None,
    }
}

/// The family of the sorts that `ann` stands for, and whether `sort` is in it.
fn family(ann: &str, sort: &str) -> Option<(&'static str, bool)> {
    let number = crate::types::is_numeric(sort);
    let shape = matches!(
        sort,
        "Point" | "Path" | "Surface" | "Solid" | "Frame" | "FrameSet" | "Group" | "Axis"
    );
    let place = shape || matches!(sort, "Anchor" | "Vec");
    // the case of a sort name has no meaning
    Some(match ann.to_ascii_lowercase().as_str() {
        "scalar" | "angle" | "distance" | "length" | "count" | "index" | "scale" | "ratio"
        | "float" | "int" | "choice" => ("a number", number),
        "bool" => ("`true` or `false`", number || sort == "Bool"),
        "vec" | "vec2" | "vec3" => ("a vector", place),
        "point" | "frame" | "frameset" | "anchor" => ("a place", place),
        "solid" | "surface" | "path" | "group" | "shape" => ("a shape", shape),
        "material" => ("a material", sort == "Material"),
        "texture" => ("a texture", number || matches!(sort, "Texture" | "Vec")),
        "ease" => ("an easing curve", sort == "Ease"),
        "string" => ("a text", sort == "String"),
        _ => return None,
    })
}

/// The E-SORT text for an argument of the sort `sort` that has no meaning for the param
/// `param: ann` of the user `fn` or `shape` `name`; else `None`. It compares families and not
/// sorts, but for a count at a distance (`vocab.arg_sort_error`).
pub(crate) fn arg_sort_error(
    kind: &str,
    name: &str,
    param: &str,
    ann: &str,
    sort: &str,
) -> Option<String> {
    let number = crate::types::is_numeric(sort);
    let ann_key = ann.to_ascii_lowercase();
    if sort == "Count" && matches!(ann_key.as_str(), "distance" | "length") {
        return Some(format!(
            "{kind} `{name}` needs a distance for `{param}: {ann}`, and this argument is a count: \
             {NO_SIZE}`0.2 * n` (§16.1)"
        ));
    }
    let (said, legal) = family(ann, sort)?;
    if legal || matches!(sort, "Any" | "Empty") {
        return None;
    }
    if number && said == "a vector" {
        let ones = if ann_key == "vec2" { "(1, 1)" } else { "(1, 1, 1)" };
        return Some(format!(
            "{kind} `{name}` needs a vector for `{param}: {ann}`, and this argument is one number: \
             write `{ones}` (§16.1)"
        ));
    }
    Some(format!(
        "{kind} `{name}` needs {said} for `{param}: {ann}`, and this argument is a {sort} (§16.1)"
    ))
}

/// A call of a user `fn` or `shape` (`vocab.fn_args_error`).
#[derive(Default)]
pub(crate) struct UserCall<'a> {
    pub kind: &'a str,
    pub name: &'a str,
    /// The parameters, in order.
    pub params: &'a [&'a str],
    /// The DOFs of a shape: legal by name only.
    pub by_name: &'a [&'a str],
    pub npos: usize,
    pub named: &'a [&'a str],
    /// The params of a `fn` with a default.
    pub optional: &'a [&'a str],
    /// The clause words of the call.
    pub words: &'a [&'a str],
}

/// The E-ARG text for an argument that has no parameter, that is there twice, or (`fn`) that is
/// missing; else `None`.
pub(crate) fn fn_args_error(call: &UserCall) -> Option<String> {
    let UserCall {
        kind,
        name,
        params,
        npos,
        named,
        ..
    } = *call;
    let legal = [params, call.by_name].concat();
    let takes = if legal.is_empty() {
        "It takes no argument.".to_string()
    } else {
        format!("It takes {}.", ticked(&legal, ""))
    };
    for k in named {
        if !legal.contains(k) {
            let hint = nearest_name(k, &legal).map_or_else(
                || ".".to_string(),
                |near| format!("; did you mean `{near}:`?"),
            );
            return Some(format!(
                "{kind} `{name}` has no parameter `{k}`{hint} {takes}"
            ));
        }
    }
    if let Some(p) = params.iter().take(npos).find(|p| named.contains(p)) {
        return Some(format!(
            "{kind} `{name}` has `{p}` twice, by position and by name"
        ));
    }
    if npos > params.len() {
        return Some(format!("{kind} `{name}` got {npos} arguments. {takes}"));
    }
    if let Some(word) = call.words.first() {
        return Some(format!("{kind} `{name}` takes no `{word}` clause. {takes}"));
    }
    let missing = params
        .iter()
        .skip(npos)
        .find(|p| kind == "fn" && !named.contains(p) && !call.optional.contains(p));
    missing.map(|p| format!("fn `{name}` needs `{p}`. {takes}"))
}

/// The E-ARG text of a ring that is inside out (`vocab.RING_RADII`).
pub const RING_RADII: &str = "the inner radius of an `annulus` must be smaller than the \
    outer one: write `annulus(inner, outer)`";

/// The E-ARG text of a loft with no volume (`vocab.FLAT_LOFT`).
pub const FLAT_LOFT: &str = "every section of this `loft` lies in one plane, so the solid has \
    no volume. Move or turn a section out of that plane: \
    `loft(quad(1, 1), disc(0.3) |> move((0, 0, 0.5)))`";

/// The texts of the errors of `inside:` (`vocab.py`).
pub(crate) const INSIDE_TWICE: &str = "the material of an `inside:` has an `inside:` of its own. \
     A part has one body: write the material that fills it, one with no `inside:`";
pub(crate) const INSIDE_OF_A_FACE: &str = "`inside:` fills a part, and this target is a face, which \
     has no inside. Leave it out here, and write it on the part: `finish crate with: paint inside: pine`";
/// `vocab.ALPHA_OF_A_MARK`.
pub(crate) const ALPHA_OF_A_MARK: &str = "a Texture for `alpha:` wears a MARK away, and this target \
     is not a flat mark. Here `alpha:` takes a number";
pub(crate) const INSIDE_AND_DENSITY: &str = "a material with an `inside:` covers a part, and a cover \
     has no weight. Write the weight in the material under it: `inside: material(density: 510)`";

/// The code and the text for a `density:` of a material that cannot be right. The unit is
/// kg/m³ (`vocab.density_fault`).
pub(crate) fn density_fault(v: f64) -> Option<(&'static str, String)> {
    if !(v > 0.0 && v.is_finite()) {
        return Some(("E-ARG", format!("`density:` is a weight in kg/m³, and it must be more than 0; got {v}")));
    }
    if v < 25.0 {
        return Some((
            "W-RANGE",
            format!(
                "`density: {v}` is in kg/m³, so this material is lighter than most foams. \
                 If the number is in g/cm³, write `density: {}`",
                v * 1000.0
            ),
        ));
    }
    (v > 23000.0).then(|| {
        ("W-RANGE", format!("`density: {v}` is in kg/m³, and no material on Earth is so heavy (osmium has 22600)"))
    })
}

#[cfg(test)]
mod tests {
    use super::{name_hint, Callable};
    use serde_json::Value;
    use std::collections::BTreeMap;

    /// The rows come from `vocab.name_hint`, so both checkers give one text.
    #[test]
    fn a_name_hint_has_the_text_of_the_reference() {
        let rows: Vec<Value> =
            serde_json::from_str(include_str!("../tests/name_hints.json")).unwrap();
        let callable = |v: &Value| -> Callable {
            let names = v.as_object().unwrap().iter();
            names.map(|(k, f)| (k.clone(), f.as_bool().unwrap())).collect()
        };
        for r in &rows {
            let modules: BTreeMap<String, Callable> =
                r["modules"].as_object().unwrap().iter().map(|(a, m)| (a.clone(), callable(m))).collect();
            let got = name_hint(
                r["name"].as_str().unwrap(),
                r["call"].as_bool().unwrap(),
                &callable(&r["scope"]),
                &modules,
                r["elsewhere"].as_bool().unwrap(),
                r["operands"].as_array().map(|o| [o[0].as_str().unwrap(), o[1].as_str().unwrap()]),
                &BTreeMap::new(),
            );
            assert_eq!(got, r["text"].as_str().unwrap(), "{r}");
        }
        assert!(rows.len() > 100);
    }
}
