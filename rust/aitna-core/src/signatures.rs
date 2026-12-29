//! The arguments of a call: what a built-in head takes, and the E-ARG text for everything else.
//!
//! `vocab.SIGNATURES` (Python) is the one table. `signature_table.rs` is its generated twin, and
//! the functions here are the twins of `vocab.signature_error` and `vocab.fn_args_error`. The
//! checker and the evaluator both call them, so an argument that no kernel reads is never silent.

use crate::ast::{Expr, ExprKind};
use crate::signature_table::{
    ARG_HINTS, COUNT_OPERANDS, KEEPS_THE_MESH, RENAMED_ARGS, SIGNATURES, TOPOLOGY_ARGS, WORD_ARGS,
};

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
}

/// The row of `head`, or `None` for a head that is not built in.
pub(crate) fn signature(head: &str) -> Option<&'static Signature> {
    SIGNATURES
        .binary_search_by_key(&head, |(h, _)| h)
        .ok()
        .map(|i| &SIGNATURES[i].1)
}

/// The names of the operands of `head`, in order.
pub(crate) fn operand_names(head: &str) -> Vec<&'static str> {
    let ops = signature(head).map_or(&[][..], |s| s.operands);
    ops.iter().map(|o| o.trim_end_matches('?')).collect()
}

/// Does the argument `name` of the built-in `head` go into the mesh (`vocab.builds_mesh`)?
/// A head that is not built in has only its counts.
pub(crate) fn builds_mesh_named(head: &str, name: &str) -> bool {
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
pub(crate) fn nearest_name<'a>(name: &str, names: &[&'a str]) -> Option<&'a str> {
    if let Some(k) = names
        .iter()
        .find(|k| k.starts_with(name) || name.starts_with(**k))
    {
        return Some(k);
    }
    let best = names.iter().copied().min_by_key(|k| lev(name, k))?;
    (lev(name, best) <= (name.chars().count() / 3).max(1)).then_some(best)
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
        .find(|p| kind == "fn" && !named.contains(p));
    missing.map(|p| format!("fn `{name}` needs `{p}`. {takes}"))
}
