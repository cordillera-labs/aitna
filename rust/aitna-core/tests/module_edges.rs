//! Which modules of `aitna-core` use each other in a circle.
//!
//! A module that is in no circle can be read, tested and built with the modules below it alone. So
//! the largest circle is a ratchet: it can get smaller and not larger. When this test fails, a new
//! `crate::…` path closed a circle. Move the item that the path needs into a module below both. The
//! plan is `agent-plans/2026-12-31-core-modules.md`.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

/// The modules in the largest circle. Write the new number when it goes down.
const LARGEST: usize = 56;

/// The text with no comment, no string and no character: each of them becomes a space.
fn code(text: &str) -> String {
    let c: Vec<char> = text.chars().collect();
    let (mut out, mut i) = (String::new(), 0);
    let at = |i: usize| c.get(i).copied().unwrap_or('\0');
    while i < c.len() {
        let word = i > 0 && (at(i - 1).is_alphanumeric() || at(i - 1) == '_');
        // `r"…"`, `r#"…"#`, and the same after `b`
        let raw = if at(i) == 'b' && at(i + 1) == 'r' { i + 1 } else { i };
        let hashes = (raw + 1..).take_while(|&k| at(k) == '#').count();
        if at(i) == '/' && at(i + 1) == '/' {
            while i < c.len() && at(i) != '\n' {
                i += 1;
            }
            continue;
        } else if at(i) == '/' && at(i + 1) == '*' {
            let mut depth = 1;
            i += 2;
            while i < c.len() && depth > 0 {
                match (at(i), at(i + 1)) {
                    ('/', '*') => (depth, i) = (depth + 1, i + 1),
                    ('*', '/') => (depth, i) = (depth - 1, i + 1),
                    _ => {}
                }
                i += 1;
            }
        } else if !word && at(raw) == 'r' && at(raw + 1 + hashes) == '"' {
            i = raw + 2 + hashes;
            while i < c.len() && !(at(i) == '"' && (1..=hashes).all(|k| at(i + k) == '#')) {
                i += 1;
            }
            i += 1 + hashes;
        } else if at(i) == '"' {
            i += 1;
            while i < c.len() && at(i) != '"' {
                i += if at(i) == '\\' { 2 } else { 1 };
            }
            i += 1;
        } else if at(i) == '\'' && (at(i + 1) == '\\' || at(i + 2) == '\'') {
            i += if at(i + 1) == '\\' { 3 } else { 2 };
            while i < c.len() && at(i) != '\'' {
                i += 1;
            }
            i += 1;
        } else {
            out.push(at(i));
            i += 1;
            continue;
        }
        out.push(' ');
    }
    out
}

/// The words and the marks of `code`, without each item that `#[cfg(test)]` marks.
fn tokens(code: &str) -> Vec<String> {
    let mut all: Vec<String> = Vec::new();
    let mut word = String::new();
    for ch in code.chars().chain([' ']) {
        if ch.is_alphanumeric() || ch == '_' {
            word.push(ch);
            continue;
        }
        if !word.is_empty() {
            all.push(std::mem::take(&mut word));
        }
        if !ch.is_whitespace() {
            all.push(ch.to_string());
        }
    }
    let (mut out, mut i) = (Vec::new(), 0);
    let test = ["#", "[", "cfg", "(", "test", ")", "]"];
    while i < all.len() {
        if !all[i..].iter().take(test.len()).eq(test.iter()) {
            out.push(all[i].clone());
            i += 1;
            continue;
        }
        // the item ends at a `;` or a `,`, or with its first `{ … }`, outside of `( … )` and `[ … ]`
        let (mut depth, mut braces) = (0i32, 0i32);
        i += test.len();
        while i < all.len() {
            let t = all[i].as_str();
            i += 1;
            match t {
                "(" | "[" => depth += 1,
                ")" | "]" => depth -= 1,
                "{" => braces += 1,
                "}" => {
                    braces -= 1;
                    if braces == 0 && depth == 0 {
                        break;
                    }
                }
                ";" | "," if depth == 0 && braces == 0 => break,
                _ => {}
            }
        }
    }
    out
}

/// The first name of each path of a `use` tree, and the place after the tree.
fn heads(t: &[String], mut i: usize, out: &mut Vec<String>) -> usize {
    if t.get(i).map(String::as_str) != Some("{") {
        out.extend(t.get(i).cloned());
        return i + 1;
    }
    let (mut depth, mut first) = (0, true);
    while i < t.len() {
        match t[i].as_str() {
            "{" => depth += 1,
            "}" => depth -= 1,
            "," if depth == 1 => first = true,
            w if depth == 1 && first => {
                out.push(w.to_string());
                first = false;
            }
            _ => {}
        }
        i += 1;
        if depth == 0 {
            break;
        }
    }
    i
}

type Edges = BTreeMap<String, BTreeMap<String, usize>>;

/// Module → the modules that it uses, with the number of the paths.
fn edges() -> Edges {
    fn files(dir: &Path, out: &mut Vec<std::path::PathBuf>) {
        for e in std::fs::read_dir(dir).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() {
                files(&p, out);
            } else if p.extension().is_some_and(|x| x == "rs") {
                out.push(p);
            }
        }
    }
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut all = Vec::new();
    files(&src, &mut all);
    all.sort();
    let name = |p: &Path| {
        let first = p.strip_prefix(&src).unwrap().iter().next().unwrap().to_str().unwrap().to_string();
        first.trim_end_matches(".rs").to_string()
    };
    let names: BTreeSet<String> = all.iter().map(|p| name(p)).filter(|n| n != "lib").collect();
    let mut out: Edges = names.iter().map(|n| (n.clone(), BTreeMap::new())).collect();
    for p in all.iter().filter(|p| name(p) != "lib") {
        // a file `tests.rs` of a folder is a module of tests
        if p.file_stem().is_some_and(|s| s == "tests") {
            continue;
        }
        let from = name(p);
        let t = tokens(&code(&std::fs::read_to_string(p).unwrap()));
        let mut i = 0;
        while i + 3 < t.len() {
            if t[i] == "crate" && t[i + 1] == ":" && t[i + 2] == ":" {
                let mut to = Vec::new();
                i = heads(&t, i + 3, &mut to);
                for m in to.into_iter().filter(|m| *m != from && names.contains(m)) {
                    *out.get_mut(&from).unwrap().entry(m).or_default() += 1;
                }
            } else {
                i += 1;
            }
        }
    }
    out
}

/// The circles, the largest one first: two modules are in one circle when each reaches the other.
fn circles(edges: &Edges) -> Vec<Vec<String>> {
    let reach: BTreeMap<&String, BTreeSet<&String>> = (edges.keys())
        .map(|from| {
            let (mut seen, mut todo) = (BTreeSet::new(), vec![from]);
            while let Some(m) = todo.pop() {
                todo.extend(edges[m].keys().filter(|n| seen.insert(*n)));
            }
            (from, seen)
        })
        .collect();
    let (mut done, mut out) = (BTreeSet::new(), Vec::new());
    for a in edges.keys() {
        if done.contains(a) || !reach[a].contains(a) {
            continue;
        }
        let circle: Vec<String> =
            edges.keys().filter(|b| reach[a].contains(b) && reach[b].contains(a)).cloned().collect();
        done.extend(edges.keys().filter(|b| circle.contains(b)));
        out.push(circle);
    }
    out.sort_by_key(|c| std::cmp::Reverse(c.len()));
    out
}

#[test]
fn the_largest_circle_of_modules_does_not_grow() {
    let edges = edges();
    let circles = circles(&edges);
    let largest = circles.first().map_or(0, Vec::len);
    if std::env::var("AITNA_MODULE_EDGES").is_ok() {
        for (from, to) in &edges {
            println!("{from}: {}", to.iter().map(|(m, n)| format!("{m} {n}")).collect::<Vec<_>>().join(", "));
        }
    }
    assert!(
        largest <= LARGEST,
        "{largest} modules use each other in a circle, and {LARGEST} did before. A new `crate::` path closed it: \
         move what it needs into a module below both. The circle: {}",
        circles[0].join(", ")
    );
    assert_eq!(largest, LARGEST, "the largest circle got smaller: write {largest} for LARGEST");
}

#[test]
fn the_reader_sees_paths_and_no_text_and_no_test() {
    let src = r##"
        use crate::{a::{x, y}, b, c as d};
        // crate::no1
        /* crate::no2 /* deep */ crate::no3 */
        const T: (&str, &str, char, char) = ("crate::no4 \" crate::no5", r#"crate::no6 " "#, '"', '\'');
        fn f<'a>(v: &'a crate::e::T) { crate::g(); }
        #[cfg(test)]
        use crate::no7;
        struct S { #[cfg(test)] n: crate::no8::T, m: crate::h::T }
        #[cfg(test)]
        mod tests { fn f() { crate::no9(); } }
        type Last = crate::i::T;
    "##;
    let t = tokens(&code(src));
    let mut got = Vec::new();
    for i in 0..t.len() {
        if t[i] == "crate" {
            heads(&t, i + 3, &mut got);
        }
    }
    assert_eq!(got, ["a", "b", "c", "e", "g", "h", "i"]);
}
