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
    // a part that the build lost is an error, and no directive hides it
    assert!(!Suppressions::scan("# aitna-ignore-file").silences_parts("E-DROP", &[]));
}
