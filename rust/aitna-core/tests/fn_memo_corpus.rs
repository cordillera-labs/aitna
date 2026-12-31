//! The memo of repeated `fn` calls (`aitna_core::fn_memo`) over the corpus.
//!
//! Every top-level shape of `aitna/eval/programs`, `aitna/gallery` and
//! `aitna/assets/lib` compiles in the three modes, at its repo path so that an
//! `import` resolves. The wire, or the refusal, must be the same bytes. `Verify`
//! also evaluates each kept call again and panics where the result, its exact
//! form, or a name that it reads differs.
//!
//! The corpus repeats few calls: 23 at the time of writing. This test shows that
//! the memo changes no asset. The tests of the memo itself, and its random
//! programs, are in `src/fn_memo.rs`.

use std::collections::BTreeMap;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::Path;

use aitna_core::ast::StmtKind;
use aitna_core::compile::compile_static_in;
use aitna_core::fn_memo::{set_mode, verified_calls, Mode};

#[test]
fn the_corpus_compiles_to_the_same_bytes_in_each_mode() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let (mut shapes, mut files) = (0, Vec::new());
    // the models are for the daily run (`grammar_freeze/corpus.py`)
    let daily = std::env::var("AITNA_CORPUS").is_ok_and(|v| v == "daily");
    for dir in ["aitna/eval/programs", "aitna/assets/lib"].into_iter().chain(daily.then_some("aitna/gallery")) {
        let entries = std::fs::read_dir(root.join(dir)).unwrap_or_else(|e| panic!("{dir}: {e}"));
        files.extend(entries.map(|e| e.unwrap().path()).filter(|p| p.extension().is_some_and(|x| x == "aitna")));
    }
    files.sort();
    for path in &files {
        let src = std::fs::read_to_string(path).unwrap();
        let Ok(prog) = aitna_core::parse(&src) else { continue };
        for st in &prog {
            let StmtKind::Shape { name, body } = &st.kind else { continue };
            shapes += 1;
            let run = |mode| {
                set_mode(mode);
                let out = catch_unwind(AssertUnwindSafe(|| {
                    compile_static_in(name, body, &src, None, &BTreeMap::new(), &prog, path.parent())
                        .and_then(|ir| ir.try_to_wire())
                }));
                set_mode(Mode::On);
                // a construct outside the port can panic; it must do so in each mode
                out.unwrap_or_else(|p| {
                    let text = p.downcast_ref::<String>().cloned();
                    Err(format!("panic: {}", text.as_deref().or(p.downcast_ref::<&str>().copied()).unwrap_or("?")))
                })
            };
            let off = run(Mode::Off);
            for mode in [Mode::On, Mode::Verify] {
                let got = run(mode);
                assert!(got == off, "{}::{name} differs in {mode:?}: {:?}", path.display(), got.err());
            }
        }
    }
    eprintln!("{} files, {shapes} shapes, {} kept calls verified", files.len(), verified_calls());
    assert!(shapes > 300, "the corpus is there: {shapes}");
    assert!(verified_calls() > 0, "the corpus uses the memo: {}", verified_calls());
}
