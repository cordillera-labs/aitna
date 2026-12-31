//! The `# aitna-ignore` directives against the table that the Python kernel reads too
//! (`aitna/bpy/test_eval.py::test_ignore_table`).

use aitna_core::suppress::Suppressions;
use serde_json::Value;

fn table() -> Value {
    serde_json::from_str(include_str!("ignore_cases.json")).unwrap()
}

fn rows(v: &Value) -> &[Value] {
    v.as_array().unwrap()
}

#[test]
fn the_scan_reads_each_directive_as_the_reference() {
    for case in rows(&table()["scan"]) {
        let sup = Suppressions::scan(case["src"].as_str().unwrap());
        for (key, want) in [("covers", true), ("not", false)] {
            for row in rows(&case[key]) {
                let got = sup.covers(row[0].as_str().unwrap(), row[1].as_u64().unwrap() as u32);
                assert_eq!(got, want, "{row} in {case}");
            }
        }
    }
}

#[test]
fn the_checker_obeys_a_directive_and_keeps_each_error() {
    for case in rows(&table()["check"]) {
        let src = case["src"].as_str().unwrap();
        let diags = aitna_core::sem::check_src(&aitna_core::parse(src).unwrap(), src);
        let codes: Vec<&str> = diags.iter().map(|d| d.code).collect();
        assert_eq!(serde_json::json!(codes), case["codes"], "{src}");
        if let Some(line) = case["line"].as_u64() {
            let last = diags.last().unwrap();
            assert!(last.msg.contains(case["text"].as_str().unwrap()), "{}", last.msg);
            let at = last.span.start as usize;
            assert_eq!(src[..at].matches('\n').count() as u64 + 1, line, "{src}");
            assert!(src[at..].starts_with("aitna-ignore"));
        }
    }
}

#[test]
fn a_row_of_a_build_reads_the_lines_of_its_parts() {
    for case in rows(&table()["review"]) {
        let sup = Suppressions::scan(case["src"].as_str().unwrap());
        for row in rows(&case["rows"]) {
            let parts: Vec<String> = serde_json::from_value(row[1].clone()).unwrap();
            let got = sup.silences_parts(row[0].as_str().unwrap(), &parts);
            assert_eq!(got, row[2].as_bool().unwrap(), "{row} in {case}");
        }
    }
    for case in rows(&table()["unused"]) {
        let sup = Suppressions::scan(case["src"].as_str().unwrap());
        let mut seen = std::collections::HashSet::new();
        for row in rows(&case["rows"]) {
            let parts: Vec<String> = serde_json::from_value(row[1].clone()).unwrap();
            let code = row[0].as_str().unwrap();
            seen.extend(sup.lines(code, &parts).into_iter().map(|l| (code.to_string(), l)));
        }
        let ran: Vec<&str> = rows(&case["ran"]).iter().map(|v| v.as_str().unwrap()).collect();
        let off = |c: &str| rows(&case["not_run"]).iter().any(|n| n == c);
        let says: Vec<String> = sup
            .unused(&seen, &ran, off)
            .into_iter()
            .map(|(d, msg)| format!("line {}: {msg}", d.line))
            .collect();
        assert_eq!(serde_json::json!(says), case["says"], "{case}");
    }
    // a part that the build lost is an error, and no directive hides it
    assert!(!Suppressions::scan("# aitna-ignore-file: E-DROP").silences_parts("E-DROP", &[]));
}
