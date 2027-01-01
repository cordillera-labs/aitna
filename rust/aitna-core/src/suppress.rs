//! The `# aitna-ignore` directives of a source text (cheatsheet, "Comments &
//! suppression"). The twin of `checker.py::scan_suppressions` and
//! `render.py::unsuppressed`; `tests/ignore_cases.json` holds both to one table.
//!
//! The checker, the geometry review and the build notes of an export each drop a row
//! that a directive covers. A code of severity `error` stays, and so does every `E-` code
//! of the review: no source can silence its way to VALID. A directive that names no code is
//! `E-IGNORE`, and a code that matches no row is `W-IGNORE`.

use std::collections::{HashMap, HashSet};

/// One `# aitna-ignore…` comment.
#[derive(Debug)]
pub struct Directive {
    /// Its own line, from 1.
    pub line: u32,
    /// The byte offset of the word `aitna-ignore` in the source.
    pub at: usize,
    /// The line that it covers. `None` is the whole file.
    pub target: Option<u32>,
    /// The codes in the order of the text. An empty list names no code, and hides nothing.
    pub codes: Vec<String>,
}

/// The directives of one source text.
#[derive(Debug, Default)]
pub struct Suppressions {
    pub directives: Vec<Directive>,
    /// part name -> the line of its last `part <name> =`
    parts: HashMap<String, u32>,
    /// the line of each `finish`, and the words of its target
    finishes: Vec<(u32, Vec<String>)>,
}

/// A row about the look of a part: a directive on its `finish` line covers it too.
const LOOK_CODES: [&str; 1] = ["W-GRAIN-ACROSS"];

/// A word character of the directive grammar: Python's `\w`.
fn word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

const WORD: &str = "aitna-ignore";

/// The first directive of a line at or after `from`: its place, its kind (`""`, `"-next"`,
/// `"-file"`) and the text after it.
fn directive(line: &str, from: usize) -> Option<(usize, &'static str, &str)> {
    line[from..].match_indices(WORD).find_map(|(at, _)| {
        let rest = &line[from + at + WORD.len()..];
        // the longer word first, and the plain one when a letter follows it (`-nextdoor`)
        ["-next", "-file", ""].into_iter().find_map(|kind| {
            let after = rest.strip_prefix(kind)?;
            (!after.starts_with(word)).then_some((from + at, kind, after))
        })
    })
}

/// The codes in the text of a directive, up to the next comment marker.
fn codes(text: &str) -> Vec<String> {
    let end = [text.find('#'), text.find("--")].into_iter().flatten().min();
    let text = &text.as_bytes()[..end.unwrap_or(text.len())];
    let tail = |b: &u8| b.is_ascii_uppercase() || b.is_ascii_digit() || *b == b'-';
    let (mut out, mut i) = (Vec::new(), 0);
    while i + 2 < text.len() {
        if text[i].is_ascii_uppercase() && text[i + 1] == b'-' && tail(&text[i + 2]) {
            let n = text[i + 2..].iter().take_while(|b| tail(b)).count();
            let code = String::from_utf8_lossy(&text[i..i + 2 + n]).into_owned();
            if !out.contains(&code) {
                out.push(code);
            }
            i += 2 + n;
        } else {
            i += 1;
        }
    }
    out
}

/// The name in a line `part <name> =`.
fn part_name(line: &str) -> Option<&str> {
    let rest = line.trim_start().strip_prefix("part")?;
    let name = rest.trim_start();
    let end = name.find(|c| !word(c))?;
    (name.len() < rest.len() && end > 0 && name[end..].trim_start().starts_with('='))
        .then_some(&name[..end])
}

/// The words of `<target>` in a line `finish <target> with`.
fn finish_words(line: &str) -> Option<Vec<String>> {
    let rest = line.trim_start().strip_prefix("finish")?;
    let target = rest.trim_start();
    let ends = |at: usize| {
        target[..at].ends_with(char::is_whitespace) && !target[at + 4..].starts_with(word)
    };
    let (at, _) = target.match_indices("with").find(|&(at, _)| ends(at))?;
    let words = target[..at].split(|c| !word(c)).filter(|w| !w.is_empty());
    (target.len() < rest.len()).then(|| words.map(String::from).collect())
}

/// Lines between a comment and the row that it can mean. The twin is `checker.py::_NEAR`.
const NEAR: u32 = 20;

impl Directive {
    fn takes(&self, line: u32) -> bool {
        self.target.is_none_or(|t| t == line)
    }

    /// The text of `E-IGNORE`, for a directive that names no code.
    pub fn no_code(&self) -> String {
        let kind = match self.target {
            None => "-file",
            Some(t) if t > self.line => "-next",
            _ => "",
        };
        format!(
            "this `aitna-ignore` names no code, so it hides nothing. Write the code of the row, \
             for example `# aitna-ignore{kind}: I-LET`"
        )
    }
}

/// The places of `vocab.CODES` that can emit `code`.
fn places(code: &str) -> &'static [&'static str] {
    let table = crate::signature_table::CODES;
    table.binary_search_by_key(&code, |(c, _)| c).map_or(&[], |i| table[i].1)
}

impl Suppressions {
    pub fn scan(src: &str) -> Suppressions {
        let mut out = Suppressions::default();
        let mut start = 0;
        for (line, text) in (1u32..).zip(src.split('\n')) {
            let begin = start;
            start += text.len() + 1;
            if let Some(name) = part_name(text) {
                out.parts.insert(name.to_string(), line);
            }
            out.finishes.extend(finish_words(text).map(|w| (line, w)));
            // `--` is the comment marker of the source before the grammar freeze
            let marks = [text.find('#').map(|i| (i, 1)), text.find("--").map(|i| (i, 2))];
            let Some((mark, width)) = marks.into_iter().flatten().min() else { continue };
            let Some((at, kind, rest)) = directive(text, mark + width) else { continue };
            // a directive in backticks is quoted text
            if text[mark..at].matches('`').count() % 2 == 1 {
                continue;
            }
            let codes = codes(rest);
            // with no code, only the form of a directive is one: at a comment marker, or with a colon
            let head = text[..at].trim_end();
            let formed = head.ends_with('#') || head.ends_with("--") || rest.trim_start().starts_with(':');
            if codes.is_empty() && !formed {
                continue;
            }
            let target = match kind {
                "-file" => None,
                "-next" => Some(line + 1),
                _ => Some(line),
            };
            out.directives.push(Directive { line, at: begin + at, target, codes });
        }
        out
    }

    /// Does a directive cover `code` on `line`? Line 0 is a row with no line: only a directive
    /// for the file covers it.
    pub fn covers(&self, code: &str, line: u32) -> bool {
        self.directives.iter().any(|d| d.takes(line) && d.codes.iter().any(|c| c == code))
    }

    /// Is this row of the checker silenced?
    pub fn silences(&self, code: &str, line: u32) -> bool {
        crate::vocab::severity(code) != "error" && self.covers(code, line)
    }

    /// Is this row of a build silenced? It has no line, so it reads the line of each part
    /// that it names.
    pub fn silences_parts(&self, code: &str, parts: &[String]) -> bool {
        if code.starts_with("E-") {
            return false;
        }
        self.lines(code, parts).iter().any(|l| self.covers(code, *l))
    }

    /// The line of each part of a row, and line 0 for a row with no known part. The row of a look
    /// ([`LOOK_CODES`]) also reads the line of a part inside its own shape, and of each `finish`
    /// that names it. The twin is `checker.py::_row_lines`.
    pub fn lines(&self, code: &str, parts: &[String]) -> Vec<u32> {
        let mut lines: Vec<u32> = parts.iter().filter_map(|p| self.parts.get(p).copied()).collect();
        if LOOK_CODES.contains(&code) {
            lines.extend(parts.iter().filter_map(|p| self.parts.get(p.rsplit("__").next()?).copied()));
            let named = |w: &String| {
                !w.bytes().all(|b| b.is_ascii_digit()) && parts.iter().any(|p| p.split("__").any(|s| s == w))
            };
            let on = |ws: &[String]| ws == ["all"] || ws.iter().any(named);
            lines.extend(self.finishes.iter().filter(|(_, ws)| on(ws)).map(|(l, _)| *l));
        }
        if lines.is_empty() {
            vec![0]
        } else {
            lines
        }
    }

    /// Each code of a directive that no row of this command matches, with the text of the
    /// `W-IGNORE` row. `rows` holds `(code, line)`. `ran` holds the places of `vocab.CODES` that
    /// this command ran, and `quiet` tells a code of them whose rule did not run. A code that no
    /// kernel has is a fact of the checker. The twin is `checker.py::unused_ignores`.
    pub fn unused(
        &self,
        rows: &HashSet<(String, u32)>,
        ran: &[&str],
        quiet: impl Fn(&str) -> bool,
    ) -> Vec<(&Directive, String)> {
        let check = ran.contains(&"check");
        let mut out = Vec::new();
        for d in &self.directives {
            for code in &d.codes {
                let at = places(code);
                let error = code.starts_with("E-") && !at.is_empty(); // it can match, and it stays
                let matches = || rows.iter().any(|(c, l)| c == code && d.takes(*l));
                if code == "W-IGNORE" || !error && matches() {
                    continue;
                }
                if error {
                    out.extend(check.then(|| {
                        let why = "is an error, and no comment can hide an error";
                        (d, format!("this ignore hides nothing: `{code}` {why}"))
                    }));
                    continue;
                }
                let why = if at.is_empty() {
                    let legal: Vec<&str> =
                        crate::signature_table::CODES.iter().map(|(c, _)| *c).collect();
                    let near = crate::signatures::nearest_name(code, &legal);
                    let hint = near.map(|n| format!(". Did you mean `{n}`?")).unwrap_or_default();
                    check.then(|| format!("`{code}` is not a code{hint}"))
                } else if at.iter().all(|p| ran.contains(p)) && !quiet(code) {
                    let place = d.target.map_or("in this file".into(), |t| format!("on line {t}"));
                    let free = |l: u32| l > 0 && !self.directives.iter().any(|o| o.codes.contains(code) && o.takes(l));
                    let near = d.target.and_then(|t| {
                        let lines = rows.iter().filter(|(c, l)| c == code && free(*l) && l.abs_diff(t) <= NEAR);
                        lines.map(|(_, l)| *l).min_by_key(|l| (l.abs_diff(t), std::cmp::Reverse(*l)))
                    });
                    let fix = near.map_or("Remove the code from the comment".into(), |l| {
                        format!("The nearest one is on line {l}: put the comment there")
                    });
                    Some(format!("there is no `{code}` {place}. {fix}"))
                } else {
                    None
                };
                out.extend(why.map(|w| (d, format!("this ignore matches nothing: {w}"))));
            }
        }
        out
    }
}
