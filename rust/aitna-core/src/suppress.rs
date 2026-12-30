//! The `# aitna-ignore` directives of a source text (cheatsheet, "Comments &
//! suppression"). The twin of `checker.py::scan_suppressions` and
//! `render.py::unsuppressed`; `tests/ignore_cases.json` holds both to one table.
//!
//! The checker, the geometry review and the build notes of an export each drop a row
//! that a directive covers. A code of severity `error` stays, and so does every `E-` code
//! of the review: no source can silence its way to VALID.

use std::collections::{HashMap, HashSet};

/// The codes that one directive names. `None` is each code.
type Codes = Option<HashSet<String>>;

/// The directives of one source text.
#[derive(Debug, Default)]
pub struct Suppressions {
    file: Vec<Codes>,
    /// line (from 1) -> the directives for it
    line: HashMap<u32, Vec<Codes>>,
    /// part name -> the line of its last `part <name> =`
    parts: HashMap<String, u32>,
}

/// A word character of the directive grammar: Python's `\w`.
fn word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// The first directive of a comment: its kind (`""`, `"-next"`, `"-file"`) and the text after it.
fn directive(comment: &str) -> Option<(&'static str, &str)> {
    const WORD: &str = "aitna-ignore";
    comment.match_indices(WORD).find_map(|(at, _)| {
        let rest = &comment[at + WORD.len()..];
        // the longer word first, and the plain one when a letter follows it (`-nextdoor`)
        ["-next", "-file", ""].into_iter().find_map(|kind| {
            let after = rest.strip_prefix(kind)?;
            (!after.starts_with(word)).then_some((kind, after))
        })
    })
}

/// The codes in the text of a directive, up to the next comment marker.
fn codes(text: &str) -> Codes {
    let end = [text.find('#'), text.find("--")].into_iter().flatten().min();
    let text = &text.as_bytes()[..end.unwrap_or(text.len())];
    let tail = |b: &u8| b.is_ascii_uppercase() || b.is_ascii_digit() || *b == b'-';
    let (mut out, mut i) = (HashSet::new(), 0);
    while i + 2 < text.len() {
        if text[i].is_ascii_uppercase() && text[i + 1] == b'-' && tail(&text[i + 2]) {
            let n = text[i + 2..].iter().take_while(|b| tail(b)).count();
            out.insert(String::from_utf8_lossy(&text[i..i + 2 + n]).into_owned());
            i += 2 + n;
        } else {
            i += 1;
        }
    }
    (!out.is_empty()).then_some(out)
}

/// The name in a line `part <name> =`.
fn part_name(line: &str) -> Option<&str> {
    let rest = line.trim_start().strip_prefix("part")?;
    let name = rest.trim_start();
    let end = name.find(|c| !word(c))?;
    (name.len() < rest.len() && end > 0 && name[end..].trim_start().starts_with('='))
        .then_some(&name[..end])
}

impl Suppressions {
    pub fn scan(src: &str) -> Suppressions {
        let mut out = Suppressions::default();
        for (line, text) in (1u32..).zip(src.split('\n')) {
            if let Some(name) = part_name(text) {
                out.parts.insert(name.to_string(), line);
            }
            // `--` is the comment marker of the source before the grammar freeze
            let Some(at) = [text.find('#'), text.find("--")].into_iter().flatten().min() else {
                continue;
            };
            let Some((kind, rest)) = directive(&text[at..]) else { continue };
            match kind {
                "-file" => out.file.push(codes(rest)),
                "-next" => out.line.entry(line + 1).or_default().push(codes(rest)),
                _ => out.line.entry(line).or_default().push(codes(rest)),
            }
        }
        out
    }

    /// Does a directive cover `code` on `line`? Line 0 is a row with no line: only a directive
    /// for the file covers it.
    pub fn covers(&self, code: &str, line: u32) -> bool {
        let names = |c: &Codes| c.as_ref().is_none_or(|c| c.contains(code));
        self.file.iter().any(names)
            || self.line.get(&line).is_some_and(|l| l.iter().any(names))
    }

    /// Is this row of the checker silenced?
    pub fn silences(&self, code: &str, line: u32) -> bool {
        crate::sem::severity(code) != "error" && self.covers(code, line)
    }

    /// Is this row of a build silenced? It has no line, so it reads the line of each part
    /// that it names.
    pub fn silences_parts(&self, code: &str, parts: &[String]) -> bool {
        if code.starts_with("E-") {
            return false;
        }
        let mut lines = parts.iter().filter_map(|p| self.parts.get(p)).peekable();
        if lines.peek().is_none() {
            return self.covers(code, 0);
        }
        lines.any(|l| self.covers(code, *l))
    }
}
