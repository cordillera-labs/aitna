//! No test stays out of CI in silence: a test of a model, and a test that a debug build ignores.

use std::fs;
use std::path::Path;

/// The folders of the models. The programs have tests of the compiler too, so `models.yml` names each one with a test.
const HOMES: [(&str, bool); 3] = [("aitna/gallery", true), ("aitna/environments", true), ("aitna/eval/programs", false)];

#[test]
fn each_file_of_the_model_tests_runs() {
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let main = fs::read_to_string("tests/models/main.rs").unwrap();
    let workflow = fs::read_to_string(repo.join(".github/workflows/models.yml")).unwrap();
    let names = |dir: &Path, end: &str| -> Vec<String> {
        let all = fs::read_dir(dir).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap());
        all.filter_map(|n| n.strip_suffix(end).map(str::to_string)).collect()
    };
    let files = names(Path::new("tests/models"), ".rs");
    assert!(files.len() > 10, "{files:?}");
    for file in files.iter().filter(|f| *f != "main") {
        assert!(main.contains(&format!("\nmod {file};")), "tests/models/main.rs has no `mod {file};`, so its tests do not run");
        let home = HOMES.iter().find_map(|&(dir, whole)| {
            let model = names(&repo.join(dir), ".aitna").into_iter().find(|m| file.starts_with(m.as_str()))?;
            Some((format!("'{dir}/{}'", if whole { "**".to_string() } else { format!("{model}.aitna") }), model))
        });
        let Some((path, model)) = home else { panic!("the name of tests/models/{file}.rs starts with no model") };
        assert!(workflow.contains(&path), "models.yml has no path {path}, so a change of `{model}` does not run its tests");
    }
}

/// The jobs build with the profile `ci`, which keeps the assertions, so they skip each test with
/// `cfg_attr(debug_assertions, ignore)`. Ten files of tests ran nowhere for that reason (2026-12-31).
#[test]
fn each_test_that_needs_a_release_build_has_a_release_job() {
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let read = |name: &str| fs::read_to_string(repo.join(".github/workflows").join(name)).unwrap();
    let (daily, generative) = (read("conformance-daily.yml"), read("generative.yml"));
    let mut found = 0;
    for krate in ["aitna-core", "aitna-cli", "aitna-wasm"] {
        for entry in fs::read_dir(repo.join("rust").join(krate).join("tests")).unwrap() {
            let path = entry.unwrap().path();
            let Ok(text) = fs::read_to_string(&path) else { continue };
            if !text.lines().any(|l| l.starts_with("#[cfg_attr(debug_assertions, ignore")) {
                continue;
            }
            found += 1;
            let name = path.file_stem().unwrap().to_str().unwrap();
            // `generative.yml` starts the gate as a Python module, and the test does no more than that
            let module = name == "generative_gate" && generative.contains("grammar_freeze.generative --gate");
            let runs = module || daily.contains(&format!("binary({name})"));
            assert!(runs, "{krate}/tests/{name}.rs has a test for a release build, and no job of CI runs it");
        }
    }
    assert!(found >= 2, "the search finds the tests: {found}");
}
