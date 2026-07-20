//! Semantic-checker conformance: the Rust `sem::check` must agree with the
//! Python reference (`aitna/checker.py`) on the SEMANTIC rows of
//! `grammar_freeze/classify.py` that need the symbol table + sort inference —
//! **E-NAME** (name resolution), **E-SORT** (dimension-by-sort + arg-sort),
//! **E-DOF** (dof-unit consistency), **E-CAP** (capability facets), **E-ARG**
//! (argument shape: arity / unknown channel / positional-where-named / enum-word
//! slots), and **E-CALL** (a non-callable binding applied to positional
//! arguments). Planar-weld coplanarity stays deferred (it needs symbolic
//! coordinate evaluation).
//!
//! Five contracts, all pinned by `grammar_freeze/gen_sem.py`:
//!
//! 1. E-NAME CLEAN over the corpus — every committed, buildable asset resolves
//!    every name. The synthetic `_boundary_*`/`_neg_*` fixtures are excluded.
//! 2. E-SORT/E-DOF/E-CAP EXPECT reproduced — the Python reference's per-asset
//!    E-DOF verdict (`tests/corpus/SEM_EXPECT`) is reproduced by `sem::check`
//!    over the frozen post-freeze corpus twin, file for file. Valid assets are
//!    almost all clean; the few that legitimately carry a diagnostic (e.g. a
//!    `cap` reaching into a sub-shape instance) are listed and must match.
//! 3. WARNING EXPECT reproduced — the reference's per-asset W-verdict
//!    (`tests/corpus/W_EXPECT`), FILTERED to the W-codes the checker has ported,
//!    is reproduced likewise. Unlike the error rows the corpus is NOT clean of
//!    warnings (idiomatic assets shadow operator heads, e.g. a `part hull`), so
//!    this is a positive-bearing multiset match. A later W-slice widens the
//!    filter (`IMPLEMENTED_W`) without regenerating W_EXPECT.
//! 4. POSITIVE over the boundary cases — each `sem_cases/` fixture parses and the
//!    checker emits the manifest's code (E-NAME / E-SORT / E-DOF / E-CAP / E-ARG /
//!    E-CALL / W-SHADOW-HEAD / W-NAME-CONST / W-RESULT-NAME / W-RANGE / W-CONST /
//!    W-EASE / W-POLYGON-FLAT). The lone E-CALL
//!    boundary uses the glued `a(2)` form so both front ends parse it; the
//!    corpus's own E-CALL (`parts_drawer`) is a pre-freeze reparse the frozen
//!    grammar removes, so it is not a corpus verdict. W-CONST / W-EASE /
//!    W-POLYGON-FLAT are CORPUS-ABSENT (no committed asset trips them), so they
//!    are NOT in `IMPLEMENTED_W` and are verified only here + by sem.rs units.
//! 5. MODULE SYSTEM verdict — each `sem_modules/` entry program, checked with
//!    that tree as the import root (`sem::check_in`), reproduces the reference's
//!    per-entry diagnostic set (`sem_modules/MANIFEST`): clean import + member
//!    typing, unknown-member E-NAME, E-IMPORT for a missing file / cycle /
//!    broken module, and — since the imported shape's authoring signature
//!    (params + independent joint DOFs) crosses the boundary — an imported
//!    instance's bad driver key (`r.scanner(wibble:…)`) is E-NAME just like a
//!    local one. Its fixtures parse under BOTH front ends (common-subset syntax,
//!    no comments), so the source itself is shared, not re-emitted.
//!
//! Regenerate the fixtures with
//!
//! ```text
//! PYTHONPATH=. python3 grammar_freeze/gen_sem.py
//! ```
//!
//! whenever the corpus or the reference checker changes. (The corpus-clean guard
//! runs over each side's own corpus — the pre/post-freeze parser split means the
//! Python and Rust file sets differ; the SEM_EXPECT keys bridge them by slug.)

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

use aitna_core::{parse, sem};

fn manifest_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

/// The ACCEPT corpus fixtures (name, source), excluding the synthetic negatives.
fn corpus_accepts() -> Vec<(String, String)> {
    let dir = manifest_dir().join("tests/corpus");
    let manifest = fs::read_to_string(dir.join("MANIFEST"))
        .expect("corpus/MANIFEST missing — run grammar_freeze/gen_conformance.py");
    let mut out = Vec::new();
    for line in manifest.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let (name, verdict) = line
            .rsplit_once(' ')
            .unwrap_or_else(|| panic!("bad manifest line: {line:?}"));
        if verdict != "ACCEPT" || name.starts_with('_') {
            continue;
        }
        let src = fs::read_to_string(dir.join(name))
            .unwrap_or_else(|e| panic!("cannot read fixture {name}: {e}"));
        out.push((name.to_string(), src));
    }
    out
}

/// The E-SORT/E-DOF/E-CAP/E-ARG codes `sem::check` emits for `src`, sorted
/// (compared as a multiset against the reference's).
fn sem_codes(name: &str, src: &str) -> Vec<String> {
    let prog =
        parse(src).unwrap_or_else(|e| panic!("ACCEPT fixture {name} failed to parse: {e}"));
    let mut codes: Vec<String> = sem::check(&prog)
        .into_iter()
        .filter(|d| matches!(d.code, "E-SORT" | "E-DOF" | "E-CAP" | "E-ARG"))
        .map(|d| d.code.to_string())
        .collect();
    codes.sort();
    codes
}

/// Every ACCEPTed corpus asset is E-NAME-clean.
#[test]
fn corpus_is_ename_clean() {
    let mut checked = 0usize;
    let mut dirty: Vec<String> = Vec::new();
    for (name, src) in corpus_accepts() {
        let prog = parse(&src)
            .unwrap_or_else(|e| panic!("ACCEPT fixture {name} failed to parse: {e}"));
        checked += 1;
        let diags = sem::check(&prog);
        let ename: Vec<&str> = diags
            .iter()
            .filter(|d| d.code == "E-NAME")
            .map(|d| d.msg.as_str())
            .collect();
        if !ename.is_empty() {
            dirty.push(format!("  [{name}] {ename:?}"));
        }
    }
    assert!(checked > 200, "expected the full corpus, checked only {checked}");
    if !dirty.is_empty() {
        panic!(
            "{}/{} corpus assets are NOT E-NAME-clean (reference says they should be):\n{}",
            dirty.len(),
            checked,
            dirty.join("\n")
        );
    }
    eprintln!("E-NAME clean over {checked} corpus assets");
}

/// The Rust `sem::check` reproduces the reference's per-asset E-SORT/E-DOF
/// verdict (`SEM_EXPECT`) over the frozen corpus: clean where the reference is
/// clean, the same codes where it is not.
#[test]
fn corpus_matches_sem_expect() {
    let dir = manifest_dir().join("tests/corpus");
    // parse SEM_EXPECT: `<slug> CODE[,CODE...]` — files absent from it are clean.
    let expect_txt = fs::read_to_string(dir.join("SEM_EXPECT"))
        .expect("corpus/SEM_EXPECT missing — run grammar_freeze/gen_sem.py");
    let mut expect: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for line in expect_txt.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let (name, cs) = line
            .rsplit_once(' ')
            .unwrap_or_else(|| panic!("bad SEM_EXPECT line: {line:?}"));
        let mut codes: Vec<String> = cs.split(',').map(|s| s.to_string()).collect();
        codes.sort();
        expect.insert(name.to_string(), codes);
    }

    let mut checked = 0usize;
    let mut diverged: Vec<String> = Vec::new();
    for (name, src) in corpus_accepts() {
        checked += 1;
        let got = sem_codes(&name, &src);
        let want = expect.get(&name).cloned().unwrap_or_default();
        if got != want {
            diverged.push(format!("  [{name}] got {got:?}, reference {want:?}"));
        }
    }
    assert!(checked > 200, "expected the full corpus, checked only {checked}");
    if !diverged.is_empty() {
        panic!(
            "{}/{} corpus assets diverge from the reference E-SORT/E-DOF verdict:\n{}",
            diverged.len(),
            checked,
            diverged.join("\n")
        );
    }
    eprintln!(
        "E-SORT/E-DOF verdict reproduced over {checked} corpus assets ({} carry a diagnostic)",
        expect.len()
    );
}

/// The WARNING rows `sem::check` has ported so far. `W_EXPECT` records each
/// asset's FULL reference W-verdict; this parity filters BOTH sides to the codes
/// below, so a later W-slice extends this set (and re-runs green) without
/// touching `W_EXPECT`.
const IMPLEMENTED_W: &[&str] = &[
    "W-SHADOW-HEAD",
    "W-NAME-CONST",
    "W-RESULT-NAME",
    "W-RANGE",
    "W-DOF-UNITS",
    "W-REVOLVE-FLAT",
    "W-ANIM-LCM",
    "W-ANIM-MULTI",
    "W-REL-OVERRIDE",
];

/// The Rust `sem::check` reproduces the reference's per-asset WARNING verdict
/// (`W_EXPECT`), restricted to the ported W-codes — the corpus is NOT warning-
/// clean (idiomatic assets shadow operator heads), so this is a positive-bearing
/// multiset match, not a clean guard.
#[test]
fn corpus_matches_w_expect() {
    let dir = manifest_dir().join("tests/corpus");
    let expect_txt = fs::read_to_string(dir.join("W_EXPECT"))
        .expect("corpus/W_EXPECT missing — run grammar_freeze/gen_sem.py");
    // `<slug> CODE[,CODE...]`, filtered to the implemented set; absent files clean.
    let mut expect: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for line in expect_txt.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let (name, cs) = line
            .rsplit_once(' ')
            .unwrap_or_else(|| panic!("bad W_EXPECT line: {line:?}"));
        let mut codes: Vec<String> = cs
            .split(',')
            .filter(|c| IMPLEMENTED_W.contains(c))
            .map(|s| s.to_string())
            .collect();
        codes.sort();
        if !codes.is_empty() {
            expect.insert(name.to_string(), codes);
        }
    }

    let mut checked = 0usize;
    let mut diverged: Vec<String> = Vec::new();
    for (name, src) in corpus_accepts() {
        checked += 1;
        let prog = parse(&src)
            .unwrap_or_else(|e| panic!("ACCEPT fixture {name} failed to parse: {e}"));
        let mut got: Vec<String> = sem::check(&prog)
            .into_iter()
            .filter(|d| IMPLEMENTED_W.contains(&d.code))
            .map(|d| d.code.to_string())
            .collect();
        got.sort();
        let want = expect.get(&name).cloned().unwrap_or_default();
        if got != want {
            diverged.push(format!("  [{name}] got {got:?}, reference {want:?}"));
        }
    }
    assert!(checked > 200, "expected the full corpus, checked only {checked}");
    if !diverged.is_empty() {
        panic!(
            "{}/{} corpus assets diverge from the reference WARNING verdict:\n{}",
            diverged.len(),
            checked,
            diverged.join("\n")
        );
    }
    eprintln!(
        "warning verdict reproduced over {checked} corpus assets ({} carry a ported warning)",
        expect.len()
    );
}

/// The relation-resolution HARD errors (E-RESEAT / E-REL-OVERRIDE) are
/// CORPUS-ABSENT: no committed, buildable asset trips them. They aren't in
/// `SEM_CODES`/`IMPLEMENTED_W`, so the multiset-parity guards can't catch an
/// over-emission — this explicit guard does. (W-REL-OVERRIDE is corpus-present
/// via reactor_lid and guarded positively by `corpus_matches_w_expect`; here we
/// only assert no OTHER asset emits it either.)
#[test]
fn corpus_is_relation_hard_error_clean() {
    let mut checked = 0usize;
    let mut dirty: Vec<String> = Vec::new();
    for (name, src) in corpus_accepts() {
        let prog = parse(&src)
            .unwrap_or_else(|e| panic!("ACCEPT fixture {name} failed to parse: {e}"));
        checked += 1;
        let diags = sem::check(&prog);
        let hard: Vec<&str> = diags
            .iter()
            .filter(|d| {
                matches!(
                    d.code,
                    "E-RESEAT" | "E-REL-OVERRIDE" | "E-REL-CYCLE" | "E-REL-AMBIG" | "E-REL-CSG"
                )
            })
            .map(|d| d.code)
            .collect();
        // W-REL-OVERRIDE is expected ONLY on reactor_lid; anywhere else is a leak.
        // W-REL-OPAQUE / W-REL-STAMP are wholly corpus-absent.
        let stray_w: Vec<&str> = diags
            .iter()
            .filter(|d| {
                (d.code == "W-REL-OVERRIDE" && name != "eval__programs__reactor_lid.aitna")
                    || matches!(d.code, "W-REL-OPAQUE" | "W-REL-STAMP")
            })
            .map(|d| d.code)
            .collect();
        if !hard.is_empty() || !stray_w.is_empty() {
            dirty.push(format!("  [{name}] hard={hard:?} stray_w={stray_w:?}"));
        }
    }
    assert!(checked > 200, "expected the full corpus, checked only {checked}");
    if !dirty.is_empty() {
        panic!(
            "{} corpus asset(s) emit a relation hard error / stray W-REL-OVERRIDE \
             (all should be clean):\n{}",
            dirty.len(),
            dirty.join("\n")
        );
    }
    eprintln!("relation hard-error clean over {checked} corpus assets");
}

/// The D9 PORT-SPELLING hard errors (E-REL-SUBJECT / E-PORT-DEFAULT /
/// E-PORT-MISSING / E-PORT-VARIANT / E-PORT-PLACED / E-PORT-SUBJECT) are
/// CORPUS-ABSENT: the Python reference emits none of the six on any committed,
/// buildable asset (verified 0/213 for all six over `aitna/**/*.aitna`). None is
/// in `SEM_CODES`/`IMPLEMENTED_W`, so the multiset-parity guards FILTER them out
/// and cannot catch an over-emission — this explicit guard does (the relation-
/// hard-error precedent). The corpus DOES carry rich `attach`/joint-mount
/// relations with real `to:`/`by:` ports, frame-placed stamps, variant cycles,
/// and imported instances, so this is a LIVE exercise of the whole port-spelling
/// law (`_check_port_spellings` + its seven helpers), not a vacuous scan.
///
/// (E-PORT-PLACED cannot fire from the Rust front end at all — the frozen grammar
/// discards closure-param sorts, so no `Frame`-sorted binder is observable; see
/// `sem::tests::port_placed_frontend_gap`. It is listed here anyway so a future
/// AST that DID carry sorts would still be guarded against a corpus leak.)
#[test]
fn corpus_is_port_spelling_clean() {
    const PORT_CODES: &[&str] = &[
        "E-REL-SUBJECT",
        "E-PORT-DEFAULT",
        "E-PORT-MISSING",
        "E-PORT-VARIANT",
        "E-PORT-PLACED",
        "E-PORT-SUBJECT",
    ];
    let mut checked = 0usize;
    let mut dirty: Vec<String> = Vec::new();
    for (name, src) in corpus_accepts() {
        let prog = parse(&src)
            .unwrap_or_else(|e| panic!("ACCEPT fixture {name} failed to parse: {e}"));
        checked += 1;
        let hits: Vec<&str> = sem::check(&prog)
            .iter()
            .filter(|d| PORT_CODES.contains(&d.code))
            .map(|d| d.code)
            .collect();
        if !hits.is_empty() {
            dirty.push(format!("  [{name}] {hits:?}"));
        }
    }
    assert!(checked > 200, "expected the full corpus, checked only {checked}");
    if !dirty.is_empty() {
        panic!(
            "{} corpus asset(s) emit a D9 port-spelling error (all should be clean):\n{}",
            dirty.len(),
            dirty.join("\n")
        );
    }
    eprintln!("D9 port-spelling clean over {checked} corpus assets");
}

/// The `check_animate` ERROR/WARNING channel codes (E-DELIM / W-ANIM-DEAD /
/// E-ANIM / W-DETACH) plus the timebase-sub-check hard error E-CONSTR
/// (`period:`/`rate:` ≤ 0) are CORPUS-ABSENT: no committed asset trips them.
/// The INFO code I-RIG is present on EXACTLY ONE asset — `iris_hatch`, whose
/// `aperture` param hand-drives a `rotz` on a `ring`-replicated blade fan. The
/// INFO code I-ANIM-OVER (an `over lo..hi` that merely repeats the channel's
/// declared domain) is present on EXACTLY SEVEN assets. Neither info row is in
/// `SEM_CODES`/`IMPLEMENTED_W`, and no `SEM_EXPECT`/`W_EXPECT` line ever
/// recorded them (I-/N- rows are never frozen), so the multiset-parity guards
/// cannot catch a spurious fire — this explicit guard pins the reproduction.
/// (The over-domain / timebase E-SORT is corpus-absent too but IS in
/// `SEM_CODES`, so `corpus_matches_sem_expect` already guards it. The `animate`
/// name-gate E-NAME is covered by `corpus_is_ename_clean`.)
#[test]
fn corpus_is_animate_channel_clean() {
    const HARD_ANIM_CODES: &[&str] = &["E-DELIM", "W-ANIM-DEAD", "E-ANIM", "W-DETACH", "E-CONSTR"];
    // The exact set of corpus assets on which the reference emits I-ANIM-OVER
    // (verified by running `check_text` over `aitna/**/*.aitna`).
    const OVER_EXPECTED: &[&str] = &[
        "eval__programs__boom_crane.aitna",
        "eval__programs__gondola_line.aitna",
        "eval__programs__instrument_console.aitna",
        "eval__programs__iris_hatch.aitna",
        "eval__programs__radar_sentry.aitna",
        "eval__programs__strider_body.aitna",
        "eval__programs__work_lamp.aitna",
    ];
    let mut checked = 0usize;
    let mut dirty: Vec<String> = Vec::new();
    let mut over_seen: Vec<String> = Vec::new();
    for (name, src) in corpus_accepts() {
        let prog = parse(&src)
            .unwrap_or_else(|e| panic!("ACCEPT fixture {name} failed to parse: {e}"));
        checked += 1;
        let diags = sem::check(&prog);
        let hits: Vec<&str> = diags
            .iter()
            .filter(|d| HARD_ANIM_CODES.contains(&d.code))
            .map(|d| d.code)
            .collect();
        // I-RIG is expected ONLY on iris_hatch; anywhere else is a leak.
        let stray_irig = diags.iter().any(|d| d.code == "I-RIG")
            && name != "eval__programs__iris_hatch.aitna";
        if diags.iter().any(|d| d.code == "I-ANIM-OVER") {
            over_seen.push(name.clone());
        }
        if !hits.is_empty() || stray_irig {
            dirty.push(format!("  [{name}] hard={hits:?} stray_irig={stray_irig}"));
        }
    }
    assert!(checked > 200, "expected the full corpus, checked only {checked}");
    if !dirty.is_empty() {
        panic!(
            "{} corpus asset(s) emit a stray check_animate channel code \
             (only iris_hatch I-RIG is expected):\n{}",
            dirty.len(),
            dirty.join("\n")
        );
    }
    over_seen.sort();
    let mut over_expected: Vec<String> = OVER_EXPECTED.iter().map(|s| s.to_string()).collect();
    over_expected.sort();
    assert_eq!(
        over_seen, over_expected,
        "I-ANIM-OVER corpus footprint drifted from the reference's 7 assets"
    );
    eprintln!(
        "check_animate-channel clean over {checked} corpus assets \
         (iris_hatch I-RIG + {} I-ANIM-OVER expected)",
        OVER_EXPECTED.len()
    );
}

/// W-WHERE-REST is CORPUS-ABSENT — no committed asset carries a `where`
/// constraint that folds to FALSE at its own param defaults (the reference emits
/// it nowhere over `aitna/**/*.aitna`). It is NOT in `IMPLEMENTED_W`, so
/// `corpus_matches_w_expect` FILTERS it out and can't catch a spurious fire (a
/// buggy folder that reads a valid `where` as False) — this explicit guard does.
/// Corpus assets DO carry foldable `where`s (that fold to True or to None), so
/// this is a live exercise of `scalar_fold`, not a vacuous scan.
#[test]
fn corpus_is_where_rest_clean() {
    let mut checked = 0usize;
    let mut dirty: Vec<String> = Vec::new();
    for (name, src) in corpus_accepts() {
        let prog = parse(&src)
            .unwrap_or_else(|e| panic!("ACCEPT fixture {name} failed to parse: {e}"));
        checked += 1;
        if sem::check(&prog).iter().any(|d| d.code == "W-WHERE-REST") {
            dirty.push(format!("  [{name}]"));
        }
    }
    assert!(checked > 200, "expected the full corpus, checked only {checked}");
    assert!(
        dirty.is_empty(),
        "{} corpus asset(s) spuriously emit W-WHERE-REST (reference emits it nowhere):\n{}",
        dirty.len(),
        dirty.join("\n")
    );
    eprintln!("W-WHERE-REST clean over {checked} corpus assets");
}

/// I-TRAVEL-SEG is CORPUS-ABSENT — the reference emits it on ZERO committed
/// assets (`check_text` over `aitna/**/*.aitna`; the pre-fix conveyor_bend cleat
/// that motivated it was segmented, and every shipped travel part is either a
/// non-static `map`/`sweep` or rides a straight/sharp-cornered path). It is an
/// INFO row, so it is NOT in `IMPLEMENTED_W` and the parity multiset guard never
/// sees it — a spurious fire (the static-AABB folder or the turn integrator
/// misreading a benign path) could only be caught here. The corpus DOES carry
/// travel joints on arcs and polylines, so this is a live exercise of
/// `check_travel_seg` / `static_aabb` / the pathmath port, not a vacuous scan.
#[test]
fn corpus_is_travel_seg_clean() {
    let mut checked = 0usize;
    let mut dirty: Vec<String> = Vec::new();
    for (name, src) in corpus_accepts() {
        let prog = parse(&src)
            .unwrap_or_else(|e| panic!("ACCEPT fixture {name} failed to parse: {e}"));
        checked += 1;
        if sem::check(&prog).iter().any(|d| d.code == "I-TRAVEL-SEG") {
            dirty.push(format!("  [{name}]"));
        }
    }
    assert!(checked > 200, "expected the full corpus, checked only {checked}");
    assert!(
        dirty.is_empty(),
        "{} corpus asset(s) spuriously emit I-TRAVEL-SEG (reference emits it nowhere):\n{}",
        dirty.len(),
        dirty.join("\n")
    );
    eprintln!("I-TRAVEL-SEG clean over {checked} corpus assets");
}

/// The BINDING-CYCLE `E-CONSTR` (`check_binding_cycles`, checker.py 3893) is
/// CORPUS-ABSENT — the reference emits it on ZERO committed assets (verified by
/// running `check_text` over all 213 `aitna/**/*.aitna` assets: 0 binding-cycle
/// E-CONSTR, and 0 E-CONSTR of any kind). A binding cycle is a `let`/`part`/
/// `surface` whose defining expression transitively reads its own name; such a
/// shape would not build, so no shipped asset carries one. `E-CONSTR` is NOT in
/// `SEM_CODES`/`IMPLEMENTED_W`, so the `sem_parity`/`w_parity` multiset guards
/// FILTER it — they cannot catch a spurious binding-cycle E-CONSTR over the
/// corpus (a buggy graph/DFS that reads a benign acyclic chain as a cycle). This
/// explicit guard does. The corpus DOES carry rich `let`/`part`/`surface` chains
/// (including `double_sided front:/back:` side-handles that legitimately point
/// back at their part), so this is a live exercise of the graph builder +
/// `double_sided_names` exclusion + 3-color DFS, not a vacuous scan.
#[test]
fn corpus_is_binding_cycle_clean() {
    let mut checked = 0usize;
    let mut dirty: Vec<String> = Vec::new();
    for (name, src) in corpus_accepts() {
        let prog = parse(&src)
            .unwrap_or_else(|e| panic!("ACCEPT fixture {name} failed to parse: {e}"));
        checked += 1;
        let diags = sem::check(&prog);
        let hits: Vec<&str> = diags
            .iter()
            .filter(|d| {
                d.code == "E-CONSTR" && (d.msg.contains("cycle") || d.msg.contains("shadows"))
            })
            .map(|d| d.msg.as_str())
            .collect();
        if !hits.is_empty() {
            dirty.push(format!("  [{name}] {hits:?}"));
        }
    }
    assert!(checked > 200, "expected the full corpus, checked only {checked}");
    assert!(
        dirty.is_empty(),
        "{} corpus asset(s) spuriously emit a binding-cycle E-CONSTR (reference emits it \
         nowhere):\n{}",
        dirty.len(),
        dirty.join("\n")
    );
    eprintln!("binding-cycle E-CONSTR clean over {checked} corpus assets");
}

/// The WHERE-PREDICATE `E-CONSTR` (`check_member` WhereStmt, checker.py 2042) is
/// CORPUS-ABSENT — the reference emits it on ZERO committed assets (verified by
/// running `check_text` over all 213 `aitna/**/*.aitna` assets: 0 where-predicate
/// E-CONSTR). Every shipped `where` is a valid boolean predicate (comparisons and
/// their logical combinations), so no asset carries a non-boolean `where`. Like
/// the binding-cycle case, `E-CONSTR` is NOT in `SEM_CODES`/`IMPLEMENTED_W`, so
/// the `sem_parity`/`w_parity` multiset guards FILTER it — they cannot catch a
/// spurious where-predicate E-CONSTR over the corpus (e.g. an `infer` that mis-
/// sorts a valid comparison as non-Bool). This explicit guard does. The corpus
/// carries real `where` predicates, so this exercises the Bool/Any exemption.
#[test]
fn corpus_is_where_predicate_clean() {
    let mut checked = 0usize;
    let mut dirty: Vec<String> = Vec::new();
    for (name, src) in corpus_accepts() {
        let prog = parse(&src)
            .unwrap_or_else(|e| panic!("ACCEPT fixture {name} failed to parse: {e}"));
        checked += 1;
        let diags = sem::check(&prog);
        let hits: Vec<&str> = diags
            .iter()
            .filter(|d| d.code == "E-CONSTR" && d.msg.contains("must be a boolean predicate"))
            .map(|d| d.msg.as_str())
            .collect();
        if !hits.is_empty() {
            dirty.push(format!("  [{name}] {hits:?}"));
        }
    }
    assert!(checked > 200, "expected the full corpus, checked only {checked}");
    assert!(
        dirty.is_empty(),
        "{} corpus asset(s) spuriously emit a where-predicate E-CONSTR (reference emits it \
         nowhere):\n{}",
        dirty.len(),
        dirty.join("\n")
    );
    eprintln!("where-predicate E-CONSTR clean over {checked} corpus assets");
}

/// The PARAM/DOF-DEFAULT-IN-DOMAIN `E-CONSTR` (`check_param_domain` tail,
/// checker.py 3086) is CORPUS-ABSENT — the reference emits it on ZERO committed
/// assets (verified by running `check_text` over all 213 `aitna/**/*.aitna`
/// assets: 0 default-outside-domain E-CONSTR). Real assets never ship a default
/// that contradicts its own `in …` declaration (a range interval or a choice
/// set). Like the binding-cycle / where-predicate cases, `E-CONSTR` is NOT in
/// `SEM_CODES`/`IMPLEMENTED_W`, so the `sem_parity`/`w_parity` multiset guards
/// FILTER it — they cannot catch a spurious default-in-domain E-CONSTR over the
/// corpus (e.g. a `range_bounds`/`const_fold` misfold, a broken reversed-range
/// span, or a choice-membership inversion). This explicit guard does. The corpus
/// DOES carry rich param/DOF domains with in-range defaults (angle/ratio/count
/// ranges + choice sets), so this is a live exercise of the const-fold +
/// range-interval + choice-membership path, not a vacuous scan.
#[test]
fn corpus_is_param_default_domain_clean() {
    let mut checked = 0usize;
    let mut dirty: Vec<String> = Vec::new();
    for (name, src) in corpus_accepts() {
        let prog = parse(&src)
            .unwrap_or_else(|e| panic!("ACCEPT fixture {name} failed to parse: {e}"));
        checked += 1;
        let diags = sem::check(&prog);
        let hits: Vec<&str> = diags
            .iter()
            .filter(|d| {
                d.code == "E-CONSTR"
                    && (d.msg.contains("outside domain") || d.msg.contains("not in choice set"))
            })
            .map(|d| d.msg.as_str())
            .collect();
        if !hits.is_empty() {
            dirty.push(format!("  [{name}] {hits:?}"));
        }
    }
    assert!(checked > 200, "expected the full corpus, checked only {checked}");
    assert!(
        dirty.is_empty(),
        "{} corpus asset(s) spuriously emit a default-in-domain E-CONSTR (reference emits it \
         nowhere):\n{}",
        dirty.len(),
        dirty.join("\n")
    );
    eprintln!("param/DOF default-in-domain E-CONSTR clean over {checked} corpus assets");
}

/// E-INSTANCE and I-INERT are BOTH CORPUS-ABSENT — the reference emits neither
/// over `aitna/**/*.aitna` (0 fires each; every shipped rigged stamp uses a
/// real count and couples its driver to a moving DOF, so no `map`-fed-FrameSet
/// and no inert driver survives). E-INSTANCE is an error but is NOT in the
/// `sem_codes` multiset filter, and I-INERT is an INFO row outside
/// `IMPLEMENTED_W`, so the multiset-parity guards never see either — a spurious
/// fire (`resolve_shape_call`/`instanced_subshape` misreading a corpus of-body,
/// or the coupled/animated test inverting) could only be caught here. The corpus
/// DOES carry rigged sub-shape stamps driven by animated params (a live exercise
/// of the whole `instancing` port), so this is not a vacuous scan.
///
/// (A both-front-ends boundary fixture is impossible for these two: a stamp
/// `of {…}` body is parser-disjoint across the pre/post-freeze grammars — see the
/// note in `sem::tests`. The positive fire paths are pinned by byte-exact unit
/// tests in `sem.rs`, each confirmed against the Python reference out of band.)
#[test]
fn corpus_is_instance_clean() {
    let mut checked = 0usize;
    let mut dirty: Vec<String> = Vec::new();
    for (name, src) in corpus_accepts() {
        let prog = parse(&src)
            .unwrap_or_else(|e| panic!("ACCEPT fixture {name} failed to parse: {e}"));
        checked += 1;
        let hits: Vec<&str> = sem::check(&prog)
            .iter()
            .filter(|d| d.code == "E-INSTANCE" || d.code == "I-INERT")
            .map(|d| d.code)
            .collect();
        if !hits.is_empty() {
            dirty.push(format!("  [{name}] {hits:?}"));
        }
    }
    assert!(checked > 200, "expected the full corpus, checked only {checked}");
    assert!(
        dirty.is_empty(),
        "{} corpus asset(s) spuriously emit E-INSTANCE/I-INERT (reference emits neither):\n{}",
        dirty.len(),
        dirty.join("\n")
    );
    eprintln!("E-INSTANCE / I-INERT clean over {checked} corpus assets");
}

/// I-MOUNT is CORPUS-PRESENT — the reference emits it on 10 committed assets
/// (260 fires in all; harbor_crane alone carries 175). Unlike the other info
/// rows this warrants a positive COUNT oracle, not a cleanliness guard:
/// `sem::check` over each frozen post-freeze twin must reproduce the reference's
/// per-slug I-MOUNT count (`IMOUNT_EXPECT`) exactly — a genuine cross-parser
/// check of `suggest_joint_mounts` / `subtree` / `ref_closure` over the real
/// multi-joint rigs. An asset absent from `IMOUNT_EXPECT` must emit zero.
#[test]
fn corpus_matches_imount_expect() {
    let dir = manifest_dir().join("tests/corpus");
    let expect_txt = fs::read_to_string(dir.join("IMOUNT_EXPECT"))
        .expect("corpus/IMOUNT_EXPECT missing — run grammar_freeze/gen_sem.py");
    // `<slug> <count>` lines; files absent from it must emit zero.
    let mut expect: BTreeMap<String, usize> = BTreeMap::new();
    for line in expect_txt.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let (name, n) = line
            .rsplit_once(' ')
            .unwrap_or_else(|| panic!("bad IMOUNT_EXPECT line: {line:?}"));
        expect.insert(
            name.to_string(),
            n.parse().unwrap_or_else(|_| panic!("bad IMOUNT_EXPECT count: {line:?}")),
        );
    }

    let mut checked = 0usize;
    let mut total = 0usize;
    let mut diverged: Vec<String> = Vec::new();
    for (name, src) in corpus_accepts() {
        let prog = parse(&src)
            .unwrap_or_else(|e| panic!("ACCEPT fixture {name} failed to parse: {e}"));
        checked += 1;
        let got = sem::check(&prog).iter().filter(|d| d.code == "I-MOUNT").count();
        total += got;
        let want = expect.get(&name).copied().unwrap_or(0);
        if got != want {
            diverged.push(format!("  [{name}] got {got}, reference {want}"));
        }
    }
    assert!(checked > 200, "expected the full corpus, checked only {checked}");
    if !diverged.is_empty() {
        panic!(
            "{}/{} corpus assets diverge from the reference I-MOUNT count:\n{}",
            diverged.len(),
            checked,
            diverged.join("\n")
        );
    }
    let want_total: usize = expect.values().sum();
    assert_eq!(total, want_total, "total I-MOUNT fire count drifted");
    eprintln!(
        "I-MOUNT count reproduced over {checked} corpus assets \
         ({} carry it, {total} fires total)",
        expect.len()
    );
}

/// I-UNUSED-PARAM is CORPUS-PRESENT — the reference emits it exactly twice, both
/// on `spiral_conduit` (its helix radius/height params were left dangling after
/// the knots were hardcoded), and zero on every other asset. Like I-MOUNT this
/// warrants a positive per-slug COUNT oracle, not a cleanliness guard: `sem::check`
/// over each frozen post-freeze twin must reproduce the reference's
/// I-UNUSED-PARAM count (`IUNUSED_EXPECT`) exactly — the real over-emission guard
/// for `suggest_unused_params`' whole-body reference walk, since I-UNUSED-PARAM
/// is an INFO row absent from `SEM_CODES` (the multiset-parity guards never see
/// it). An asset absent from `IUNUSED_EXPECT` must emit zero.
#[test]
fn corpus_matches_iunused_expect() {
    let dir = manifest_dir().join("tests/corpus");
    let expect_txt = fs::read_to_string(dir.join("IUNUSED_EXPECT"))
        .expect("corpus/IUNUSED_EXPECT missing — run grammar_freeze/gen_sem.py");
    // `<slug> <count>` lines; files absent from it must emit zero.
    let mut expect: BTreeMap<String, usize> = BTreeMap::new();
    for line in expect_txt.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let (name, n) = line
            .rsplit_once(' ')
            .unwrap_or_else(|| panic!("bad IUNUSED_EXPECT line: {line:?}"));
        expect.insert(
            name.to_string(),
            n.parse().unwrap_or_else(|_| panic!("bad IUNUSED_EXPECT count: {line:?}")),
        );
    }

    let mut checked = 0usize;
    let mut total = 0usize;
    let mut diverged: Vec<String> = Vec::new();
    for (name, src) in corpus_accepts() {
        let prog = parse(&src)
            .unwrap_or_else(|e| panic!("ACCEPT fixture {name} failed to parse: {e}"));
        checked += 1;
        let got = sem::check(&prog)
            .iter()
            .filter(|d| d.code == "I-UNUSED-PARAM")
            .count();
        total += got;
        let want = expect.get(&name).copied().unwrap_or(0);
        if got != want {
            diverged.push(format!("  [{name}] got {got}, reference {want}"));
        }
    }
    assert!(checked > 200, "expected the full corpus, checked only {checked}");
    if !diverged.is_empty() {
        panic!(
            "{}/{} corpus assets diverge from the reference I-UNUSED-PARAM count:\n{}",
            diverged.len(),
            checked,
            diverged.join("\n")
        );
    }
    let want_total: usize = expect.values().sum();
    assert_eq!(total, want_total, "total I-UNUSED-PARAM fire count drifted");
    eprintln!(
        "I-UNUSED-PARAM count reproduced over {checked} corpus assets \
         ({} carry it, {total} fires total)",
        expect.len()
    );
}

/// I-CARRY is CORPUS-ABSENT — the reference emits it on ZERO committed assets
/// (`check_text` over `aitna/**/*.aitna`; every shipped rig expresses part↔joint
/// membership with `attach`/`joint`, never bare coordinates, so nothing rides a
/// moving target from outside the chain). It is an INFO row, so it is NOT in
/// `IMPLEMENTED_W` and the multiset-parity guards never see it — a spurious fire
/// (the `attach_parent` walk or `subtree`/`ref_closure` misreading a genuinely-
/// carried part) could only be caught here. The corpus DOES carry joints with
/// attaches and parts (a live exercise of `suggest_carry`), so this is not a
/// vacuous scan.
#[test]
fn corpus_is_carry_clean() {
    let mut checked = 0usize;
    let mut dirty: Vec<String> = Vec::new();
    for (name, src) in corpus_accepts() {
        let prog = parse(&src)
            .unwrap_or_else(|e| panic!("ACCEPT fixture {name} failed to parse: {e}"));
        checked += 1;
        if sem::check(&prog).iter().any(|d| d.code == "I-CARRY") {
            dirty.push(format!("  [{name}]"));
        }
    }
    assert!(checked > 200, "expected the full corpus, checked only {checked}");
    assert!(
        dirty.is_empty(),
        "{} corpus asset(s) spuriously emit I-CARRY (reference emits it nowhere):\n{}",
        dirty.len(),
        dirty.join("\n")
    );
    eprintln!("I-CARRY clean over {checked} corpus assets");
}

/// Each boundary case parses and the checker emits the manifest's code
/// (Python-authoritative, from `grammar_freeze/gen_sem.py`).
#[test]
fn boundary_positives() {
    let dir = manifest_dir().join("tests/sem_cases");
    let manifest = fs::read_to_string(dir.join("MANIFEST"))
        .expect("sem_cases/MANIFEST missing — run grammar_freeze/gen_sem.py");

    let mut total = 0usize;
    let mut misses: Vec<String> = Vec::new();
    for line in manifest.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let (name, code) = line
            .rsplit_once(' ')
            .unwrap_or_else(|| panic!("bad manifest line: {line:?}"));
        assert!(
            matches!(
                code,
                "E-NAME"
                    | "E-SORT"
                    | "E-DOF"
                    | "E-CAP"
                    | "E-ARG"
                    | "E-CALL"
                    | "W-SHADOW-HEAD"
                    | "W-NAME-CONST"
                    | "W-RESULT-NAME"
                    | "W-RANGE"
                    | "W-CONST"
                    | "W-EASE"
                    | "W-POLYGON-FLAT"
                    | "W-FRAMESET-PART"
                    | "W-PATH-PART"
                    | "W-DOF-UNITS"
                    | "W-REVOLVE-FLAT"
                    | "W-ANIM-LCM"
                    | "W-ANIM-MULTI"
                    | "W-ANIM-DEAD"
                    | "W-DETACH"
                    | "I-RIG"
                    | "E-ANIM"
                    | "E-CONSTR"
                    | "E-DELIM"
                    | "W-REL-OVERRIDE"
                    | "E-RESEAT"
                    | "E-REL-OVERRIDE"
                    | "E-REL-CYCLE"
                    | "E-REL-AMBIG"
                    | "W-REL-OPAQUE"
                    | "W-REL-STAMP"
                    | "W-WHERE-REST"
                    | "I-TRAVEL-SEG"
                    | "I-MOUNT"
                    | "I-CARRY"
                    | "E-REL-SUBJECT"
                    | "E-PORT-DEFAULT"
                    | "E-PORT-MISSING"
                    | "E-PORT-SUBJECT"
            ),
            "unexpected boundary code {code:?}"
        );
        let src = fs::read_to_string(dir.join(name))
            .unwrap_or_else(|e| panic!("cannot read fixture {name}: {e}"));
        let prog = parse(&src)
            .unwrap_or_else(|e| panic!("boundary fixture {name} failed to parse: {e}"));
        total += 1;
        let got: Vec<&str> = sem::check(&prog).iter().map(|d| d.code).collect();
        if !got.contains(&code) {
            misses.push(format!("  [{name}] expected {code}, got {got:?}"));
        }
    }

    assert!(total >= 40, "expected the boundary cases, found {total}");
    if !misses.is_empty() {
        panic!(
            "{}/{} boundary misses vs the reference:\n{}",
            misses.len(),
            total,
            misses.join("\n")
        );
    }
    eprintln!("boundary positives OK: {total} cases");
}

/// The module system (`sem::check_in`): each committed entry program under
/// `tests/sem_modules/` is checked with that tree as the import root, and the
/// module-relevant codes it emits must match the reference's per-entry verdict
/// (`sem_modules/MANIFEST`, written by `grammar_freeze/gen_sem.py`). The
/// fixtures use only common-subset syntax, so both front ends parse the SAME
/// source — a genuine cross-parser oracle for `E-IMPORT` (missing file / cycle /
/// broken module) and module-member `E-NAME`.
#[test]
fn module_positives() {
    // The rows `sem::check` implements — mirror `gen_sem.MODULE_CODES`.
    const MODULE_CODES: &[&str] = &["E-NAME", "E-IMPORT", "E-SORT", "E-DOF", "E-CAP", "E-ARG"];
    let dir = manifest_dir().join("tests/sem_modules");
    let manifest = fs::read_to_string(dir.join("MANIFEST"))
        .expect("sem_modules/MANIFEST missing — run grammar_freeze/gen_sem.py");

    let mut total = 0usize;
    let mut misses: Vec<String> = Vec::new();
    for line in manifest.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let (name, cs) = line
            .rsplit_once(' ')
            .unwrap_or_else(|| panic!("bad module manifest line: {line:?}"));
        let want: Vec<String> = if cs == "-" {
            Vec::new()
        } else {
            let mut v: Vec<String> = cs.split(',').map(|s| s.to_string()).collect();
            v.sort();
            v
        };
        let src = fs::read_to_string(dir.join(name))
            .unwrap_or_else(|e| panic!("cannot read module fixture {name}: {e}"));
        let prog = parse(&src)
            .unwrap_or_else(|e| panic!("module fixture {name} failed to parse: {e}"));
        total += 1;
        let mut got: Vec<String> = sem::check_in(&prog, &dir)
            .into_iter()
            .filter(|d| MODULE_CODES.contains(&d.code))
            .map(|d| d.code.to_string())
            .collect();
        got.sort();
        if got != want {
            misses.push(format!("  [{name}] got {got:?}, reference {want:?}"));
        }
    }

    assert!(total >= 6, "expected the module entry programs, found {total}");
    if !misses.is_empty() {
        panic!(
            "{}/{} module entries diverge from the reference verdict:\n{}",
            misses.len(),
            total,
            misses.join("\n")
        );
    }
    eprintln!("module positives OK: {total} entry programs");
}

// ===================== structure-suggestion port =====================
//
// Focused positive reproductions of the `suggest_structure` /
// `suggest_planar_csg` / `suggest_hollow` advisory codes. Each source is
// confirmed to trigger exactly the same code in the Python reference (see
// `grammar_freeze/regressions/`), and the convergence gate
// (`grammar_freeze/check_regressions`) proves py == rust on the same fixtures.
// These are unit-level guards so a regression is caught by `cargo test` alone.

/// Count of `code` emitted by the default checker over `src`.
fn count_code(src: &str, code: &str) -> usize {
    let prog = parse(src).unwrap_or_else(|e| panic!("source failed to parse: {e}"));
    sem::check(&prog).iter().filter(|d| d.code == code).count()
}

#[test]
fn structure_i_array_fires_on_repeated_parts() {
    let src = "arr = shape {\n  \
        part a = cyl(1,1) |> move((2,0,0))\n  \
        part b = cyl(1,1) |> move((4,0,0))\n  \
        part c = cyl(1,1) |> move((6,0,0))\n}";
    assert_eq!(count_code(src, "I-ARRAY"), 1);
    assert_eq!(count_code(src, "I-MIRROR"), 0);
}

#[test]
fn structure_i_mirror_fires_on_reflected_pair() {
    let src = "mir = shape {\n  \
        part l = cyl(1,1) |> move((2,0,0))\n  \
        part r = cyl(1,1) |> move((-2,0,0))\n}";
    assert_eq!(count_code(src, "I-MIRROR"), 1);
    assert_eq!(count_code(src, "I-ARRAY"), 0);
}

#[test]
fn structure_i_double_sided_fires_on_one_sided_flat() {
    let src = "flat = shape {\n  part f = disc(1)\n}";
    assert_eq!(count_code(src, "I-DOUBLE-SIDED"), 1);
}

#[test]
fn structure_i_let_fires_on_duplicated_subexpr() {
    let src = "l = shape {\n  \
        part a = cyl(1,1) |> move((2,3,4)) |> rotz(0.5)\n  \
        part b = cyl(1,1) |> move((2,3,4)) |> rotz(0.5) |> move((9,0,0))\n}";
    assert_eq!(count_code(src, "I-LET"), 1);
}

#[test]
fn planar_csg_fires_on_equal_height_coaxial_cyls() {
    let src = "ring = shape {\n  part b = cyl(2,1) ∖ cyl(1,1)\n}";
    assert_eq!(count_code(src, "I-PLANAR-CSG"), 1);
    // the flat-ring idiom is I-PLANAR-CSG's, never I-HOLLOW's.
    assert_eq!(count_code(src, "I-HOLLOW"), 0);
}

#[test]
fn hollow_fires_on_concentric_same_kind_inset() {
    let src = "hol = shape {\n  part b = sphere(2) ∖ sphere(1)\n}";
    assert_eq!(count_code(src, "I-HOLLOW"), 1);
    assert_eq!(count_code(src, "I-PLANAR-CSG"), 0);
}

#[test]
fn hollow_skips_placed_off_centre_cut() {
    // a moved subtrahend is a genuine notch, not a concentric hollow.
    let src = "notch = shape {\n  part b = cube(2) ∖ (cube(1) |> move((0.5,0,0)))\n}";
    assert_eq!(count_code(src, "I-HOLLOW"), 0);
}

/// S-BEVEL is a STYLE rule — opt-in per rule, suppressed by the default
/// [`sem::check`] (matching `check_text(..., styles=None)`), so the default
/// path and the `check_regressions` gate see nothing. Enabling the style pass
/// (`sem::check_styled`) surfaces it on a hard-cornered solid; a bevelled solid
/// stays clean.
#[test]
fn s_bevel_is_style_gated() {
    let src = "b = shape {\n  part body = cube(1)\n}";
    let prog = parse(src).expect("parse");
    // default: style rules off — nothing.
    assert_eq!(sem::check(&prog).iter().filter(|d| d.code == "S-BEVEL").count(), 0);
    // styles enabled: the chamfer suggestion fires.
    assert_eq!(
        sem::check_styled(&prog, &["all"]).iter().filter(|d| d.code == "S-BEVEL").count(),
        1
    );
    // a chamfered solid is clean even with styles on.
    let beveled = "b = shape {\n  part body = cube(1) |> bevel(0.1)\n}";
    let bprog = parse(beveled).expect("parse");
    assert_eq!(
        sem::check_styled(&bprog, &["all"]).iter().filter(|d| d.code == "S-BEVEL").count(),
        0
    );
}

/// Count of a single S-* style code under `check_styled(&["all"])`.
fn style_count(src: &str, code: &str) -> usize {
    let prog = parse(src).expect("parse");
    // style rules are off on the default path (parity with `styles=None`).
    assert_eq!(
        sem::check(&prog).iter().filter(|d| d.code == code).count(),
        0,
        "{code} leaked into the DEFAULT (style-off) path"
    );
    sem::check_styled(&prog, &["all"]).iter().filter(|d| d.code == code).count()
}

/// S-NAMING — a `part`/`let`/`param` with a single/double-letter name. Confirmed
/// against `check_text(styles={'all'})`.
#[test]
fn s_naming_fires_on_short_binding() {
    let src = "w = shape {\n  part b = cube(1)\n}";
    assert_eq!(style_count(src, "S-NAMING"), 1);
}

/// S-ANNOTATE — an un-annotated `let` whose RHS head (a frame `@`) hides its sort.
#[test]
fn s_annotate_fires_on_nonobvious_let() {
    let src = "widget = shape {\n  let corner = box_body @ center\n  part box_body = cube(1)\n}";
    assert_eq!(style_count(src, "S-ANNOTATE"), 1);
}

/// S-SQRT — the spelled-out `sqrt(…)` call (the `√` glyph is a `Unary`, exempt).
#[test]
fn s_sqrt_fires_on_spelled_call() {
    let src = "widget = shape {\n  let diagonal = sqrt(2.0)\n  part body = cube(diagonal)\n}";
    assert_eq!(style_count(src, "S-SQRT"), 1);
    // the √ glyph parses to Unary("√"), never a Call — so it never fires.
    let glyph = "widget = shape {\n  let diagonal = √2.0\n  part body = cube(diagonal)\n}";
    assert_eq!(style_count(glyph, "S-SQRT"), 0);
}

/// S-SMOOTH — a `smoothmin` field blend.
#[test]
fn s_smooth_fires_on_smoothmin() {
    let src = "widget = shape {\n  part body = smoothmin(cube(1), sphere(1))\n}";
    assert_eq!(style_count(src, "S-SMOOTH"), 1);
}

/// S-NAMEDARGS — a non-`POSITIONAL_OK` head with 3+ positional args.
#[test]
fn s_namedargs_fires_on_three_positional() {
    let src = "widget = shape {\n  part body = greeble(cube(1), 3.5, 4.5)\n}";
    assert_eq!(style_count(src, "S-NAMEDARGS"), 1);
}

/// The S-NAMEDARGS messages of a styled check, in order.
fn namedargs_msgs(src: &str) -> Vec<String> {
    let prog = parse(src).expect("parse");
    sem::check_styled(&prog, &["all"])
        .into_iter()
        .filter(|d| d.code == "S-NAMEDARGS")
        .map(|d| d.msg)
        .collect()
}

/// S-NAMEDARGS on a member/computed callee (the reference's `@apply` node): the
/// callee is NOT a nameable argument, so a 2-real-arg call must NOT fire (it did
/// under the old `pos.len() + 1` count), and a 3-real-arg call must fire naming
/// the *rendered callee* — never the internal `@apply` sentinel. Cross-checked
/// against Python `check_text(styles={'all'})` on the identical source.
#[test]
fn s_namedargs_member_computed_callee() {
    // 2 real args — no longer fires (was an off-by-one that counted the callee).
    assert_eq!(
        style_count("widget = shape {\n  part body = radar.scanner(1, 2)\n}", "S-NAMEDARGS"),
        0,
    );
    assert_eq!(
        style_count(
            "widget = shape {\n  let fns = [cube, cube]\n  part body = fns[0](1, 2)\n}",
            "S-NAMEDARGS",
        ),
        0,
    );
    // 3 real args — fires, message names the rendered callee (not `@apply`).
    let member = namedargs_msgs("widget = shape {\n  part body = radar.scanner(1, 2, 3)\n}");
    assert_eq!(member.len(), 1);
    assert!(
        member[0].starts_with("'radar.scanner' is called with 3 positional args"),
        "member callee message: {}",
        member[0],
    );
    assert!(!member[0].contains("@apply"), "sentinel leaked: {}", member[0]);
    let computed =
        namedargs_msgs("widget = shape {\n  let fns = [cube, cube]\n  part body = fns[0](1, 2, 3)\n}");
    assert_eq!(computed.len(), 1);
    assert!(
        computed[0].starts_with("'fns[0]' is called with 3 positional args"),
        "computed callee message: {}",
        computed[0],
    );
    assert!(!computed[0].contains("@apply"), "sentinel leaked: {}", computed[0]);
}

/// S-CONSTS — a literal within 5e-3 of a named constant (pi).
#[test]
fn s_consts_fires_on_pi_literal() {
    let src = "widget = shape {\n  part body = cube(1) |> rotz(3.14159)\n}";
    assert_eq!(style_count(src, "S-CONSTS"), 1);
}

/// S-MAGIC — a non-trivial literal repeated 3+ times.
#[test]
fn s_magic_fires_on_repeated_literal() {
    let src = "widget = shape {\n  part a = cube(1) |> move((7.3, 0, 0))\n  \
               part bb = cube(1) |> move((0, 7.3, 0))\n  \
               part cc = cube(1) |> move((0, 0, 7.3))\n}";
    assert_eq!(style_count(src, "S-MAGIC"), 1);
}

/// N-FINISH-OVERRIDE — two `finish` statements with the identical target: the
/// later wins, the earlier is dead. Fires once (on the overridden earlier one).
/// Confirmed against `check_text` (notices ON by default).
#[test]
fn n_finish_override_fires_on_duplicate_target() {
    let src = "widget = shape {\n  \
        let steel = material(base_color:(0.6, 0.6, 0.6), roughness:0.35)\n  \
        let brass = material(base_color:(0.8, 0.6, 0.2), roughness:0.5)\n  \
        part body = cube(1)\n  \
        finish body with:steel\n  \
        finish body with:brass\n}";
    assert_eq!(count_code(src, "N-FINISH-OVERRIDE"), 1);
    // a single finish, or two finishes on DIFFERENT targets, is silent.
    let single = "widget = shape {\n  \
        let steel = material(base_color:(0.6, 0.6, 0.6), roughness:0.35)\n  \
        part body = cube(1)\n  \
        finish body with:steel\n}";
    assert_eq!(count_code(single, "N-FINISH-OVERRIDE"), 0);
}

/// N-SINGLETON-ARRAY — a replication combinator with a LITERAL `count:1`. Only
/// a literal 1 fires; a parametric count is fine.
#[test]
fn n_singleton_array_fires_on_literal_count_one() {
    let src = "widget = shape {\n  part bolt = cyl(0.1, 0.2)\n  \
               part bolts = linear(bolt, count:1)\n}";
    assert_eq!(count_code(src, "N-SINGLETON-ARRAY"), 1);
    // count:2 is a genuine array — no notice.
    let two = "widget = shape {\n  part bolt = cyl(0.1, 0.2)\n  \
               part bolts = linear(bolt, count:2)\n}";
    assert_eq!(count_code(two, "N-SINGLETON-ARRAY"), 0);
    // a parametric count never fires (only a literal 1).
    let param = "widget = shape {\n  param n: count in 1..4 = 2\n  part bolt = cyl(0.1, 0.2)\n  \
               part bolts = linear(bolt, count:n)\n}";
    assert_eq!(count_code(param, "N-SINGLETON-ARRAY"), 0);
}

/// N-MATERIAL-COUNT — a `finish X with:[…]` list LONGER than X's literal array
/// count: the trailing materials are unused. A shorter/equal list is silent.
#[test]
fn n_material_count_fires_on_overlong_list() {
    let src = "widget = shape {\n  \
        let steel = material(base_color:(0.6, 0.6, 0.6), roughness:0.35)\n  \
        let brass = material(base_color:(0.8, 0.6, 0.2), roughness:0.5)\n  \
        let copper = material(base_color:(0.7, 0.4, 0.2), roughness:0.4)\n  \
        part bolt = cyl(0.1, 0.2)\n  \
        part bolts = linear(bolt, count:2)\n  \
        finish bolts with:[steel, brass, copper]\n}";
    assert_eq!(count_code(src, "N-MATERIAL-COUNT"), 1);
    // an equal-length list names each element exactly — no notice.
    let equal = "widget = shape {\n  \
        let steel = material(base_color:(0.6, 0.6, 0.6), roughness:0.35)\n  \
        let brass = material(base_color:(0.8, 0.6, 0.2), roughness:0.5)\n  \
        part bolt = cyl(0.1, 0.2)\n  \
        part bolts = linear(bolt, count:2)\n  \
        finish bolts with:[steel, brass]\n}";
    assert_eq!(count_code(equal, "N-MATERIAL-COUNT"), 0);
}

// ===================== advisory-lint final batch =====================
//
// Focused positive/negative reproductions of the six advisory codes ported in
// this batch (I-LABEL-NAME / I-COUPLE / I-TRAVEL / I-UNIFORM / N-RAIL-SURFACE /
// I-FILLET). Each positive source is confirmed to trigger the SAME code in the
// Python reference. I-LABEL-NAME / I-COUPLE / I-TRAVEL / I-FILLET also have
// common-subset `grammar_freeze/regressions/` fixtures (py == rust proven by
// `check_regressions`); I-UNIFORM / N-RAIL-SURFACE cannot be common-subset (they
// require a `map … of {…}` / `sweep … along …` CLAUSE, which the Python and Rust
// front ends spell mutually-exclusively — Python paren-less, Rust glued-head), so
// they are pinned here + by the corpus differential (both codes are corpus-absent,
// so the corpus multiset agrees at zero on each side).

#[test]
fn advisory_i_label_name_fires_on_arg_label_binding() {
    let src = "label_rig = shape {\n  \
        param radius: distance in 1..2 = 1\n  \
        part p = cyl(radius, 3)\n}";
    assert_eq!(count_code(src, "I-LABEL-NAME"), 1);
    // a non-label binding name is clean.
    let ok = "ok_rig = shape {\n  \
        param rad: distance in 1..2 = 1\n  \
        part p = cyl(rad, 3)\n}";
    assert_eq!(count_code(ok, "I-LABEL-NAME"), 0);
}

#[test]
fn advisory_i_couple_fires_on_parallel_uncoupled_joints() {
    let src = "couple_rig = shape {\n  \
        part blade_a = box((-1,-1,-1), (1,1,1)) |> move((2,0,0))\n  \
        part blade_b = box((-1,-1,-1), (1,1,1)) |> move((-2,0,0))\n  \
        anchor ax = axis(segment((0,0,0), (0,0,1)))\n  \
        joint fa = hinge blade_a to: ax -> a: angle in 0..1\n  \
        joint fb = hinge blade_b to: ax -> b: angle in 0..1\n}";
    assert_eq!(count_code(src, "I-COUPLE"), 1);
    // coupled DOFs (each `-> x = drive`) already share a driver → no suggestion.
    let coupled = "coupled_rig = shape {\n  \
        param drive: angle in 0..1 = 0\n  \
        part blade_a = box((-1,-1,-1), (1,1,1)) |> move((2,0,0))\n  \
        part blade_b = box((-1,-1,-1), (1,1,1)) |> move((-2,0,0))\n  \
        anchor ax = axis(segment((0,0,0), (0,0,1)))\n  \
        joint fa = hinge blade_a to: ax -> a = drive\n  \
        joint fb = hinge blade_b to: ax -> b = drive\n}";
    assert_eq!(count_code(coupled, "I-COUPLE"), 0);
}

#[test]
fn advisory_i_travel_fires_on_curved_slide_anchor() {
    let src = "travel_rig = shape {\n  \
        part car = box((-1,-1,-1), (1,1,1))\n  \
        joint sl = slide car to: (arc((0,0,0), (1,1,0), (2,0,0))) -> d: distance in 0..1\n}";
    assert_eq!(count_code(src, "I-TRAVEL"), 1);
    // a straight segment rail is what a slide wants → no steer.
    let straight = "travel_rig2 = shape {\n  \
        part car = box((-1,-1,-1), (1,1,1))\n  \
        joint sl = slide car to: (segment((0,0,0), (2,0,0))) -> d: distance in 0..1\n}";
    assert_eq!(count_code(straight, "I-TRAVEL"), 0);
}

#[test]
fn advisory_i_uniform_fires_on_index_ignoring_map() {
    let src = "uniform_rig = shape {\n  \
        part row = map(count: 4) of { i -> box((-1,-1,-1), (1,1,1)) }\n}";
    assert_eq!(count_code(src, "I-UNIFORM"), 1);
    // the closure USES its index → genuine per-instance variation, no suggestion.
    let used = "uniform_rig2 = shape {\n  \
        part row = map(count: 4) of { i -> box((-1,-1,-1), (1,1,1)) |> move((i, 0, 0)) }\n}";
    assert_eq!(count_code(used, "I-UNIFORM"), 0);
}

#[test]
fn advisory_n_rail_surface_fires_on_filled_sweep_rail() {
    let src = "nrail_rig = shape {\n  \
        part t = sweep(circle(0.2)) along disc(2)\n}";
    assert_eq!(count_code(src, "N-RAIL-SURFACE"), 1);
    // a Path rail (a segment) is exactly what the rail slot wants → clean.
    let path_rail = "nrail_rig2 = shape {\n  \
        part t = sweep(circle(0.2)) along segment((0,0,0), (2,0,0))\n}";
    assert_eq!(count_code(path_rail, "N-RAIL-SURFACE"), 0);
}

#[test]
fn advisory_i_fillet_fires_on_deprecated_k_alias() {
    let src = "fillet_rig = shape {\n  \
        part w = weld(box((-1,-1,-1), (1,1,1)), box((-1,-1,-1), (1,1,1)) |> move((0.5,0,0)), k: 0.1)\n}";
    assert_eq!(count_code(src, "I-FILLET"), 1);
    // the canonical `fillet:` spelling → no nudge.
    let canonical = "fillet_rig2 = shape {\n  \
        part w = weld(box((-1,-1,-1), (1,1,1)), box((-1,-1,-1), (1,1,1)) |> move((0.5,0,0)), fillet: 0.1)\n}";
    assert_eq!(count_code(canonical, "I-FILLET"), 0);
}

#[test]
fn advisory_i_fillet_fires_on_deprecated_k_alias_for_elbow() {
    // `elbow` shares the `fillet:` seam radius with `weld`; `k:` → I-FILLET.
    let k_src = "elbow_rig = shape {\n  \
        let r: Path = elbow(from:(0,0,0), via:(0,0,1), to:(1,0,1), k:0.2)\n  \
        part p = sweep(disc(0.05)) along r\n}";
    assert_eq!(count_code(k_src, "I-FILLET"), 1);
    assert_eq!(count_code(k_src, "E-ARG"), 0); // k: is I-FILLET, NOT an unknown arg
    // canonical `fillet:` spelling → no nudge, no error.
    let f_src = "elbow_rig2 = shape {\n  \
        let r: Path = elbow(from:(0,0,0), via:(0,0,1), to:(1,0,1), fillet:0.2)\n  \
        part p = sweep(disc(0.05)) along r\n}";
    assert_eq!(count_code(f_src, "I-FILLET"), 0);
    assert_eq!(count_code(f_src, "E-ARG"), 0);
}

#[test]
fn e_arg_fires_on_unknown_elbow_named_arg() {
    // an unknown named knob is silently dropped by the evaluator → E-ARG.
    let bad = "elbow_bad = shape {\n  \
        let r: Path = elbow(from:(0,0,0), via:(0,0,1), to:(1,0,1), wibble:0.2)\n  \
        part p = sweep(disc(0.05)) along r\n}";
    assert_eq!(count_code(bad, "E-ARG"), 1);
    // the real arg set → clean.
    let ok = "elbow_ok = shape {\n  \
        let r: Path = elbow(from:(0,0,0), via:(0,0,1), to:(1,0,1))\n  \
        part p = sweep(disc(0.05)) along r\n}";
    assert_eq!(count_code(ok, "E-ARG"), 0);
}

// ---- Stage 3: diagnostic source spans + dedup ----------------------------
//
// Every diagnostic now carries the source range it points at, and identical
// (code, span.start, msg) diagnostics are deduped (reproducing the reference's
// `(code, line, col, msg)` dedup). These pin both properties.

/// An unresolved-name E-NAME's span covers exactly the offending name.
#[test]
fn ename_span_covers_the_name() {
    let src = "s = shape {\n  part p = cyl(1,1) |> move(nope)\n}";
    let prog = parse(src).expect("parses");
    let diags = sem::check(&prog);
    let d = diags
        .iter()
        .find(|d| d.code == "E-NAME" && d.msg.contains("nope"))
        .expect("an unresolved-name E-NAME for `nope`");
    let (s, e) = (d.span.start as usize, d.span.end as usize);
    assert_eq!(&src[s..e], "nope", "E-NAME span must cover the name token");
}

/// An unknown-head E-NAME points at the head, and TWO distinct unknown heads in
/// one pipe chain (same message stem, different sites) are NOT collapsed — the
/// per-head span keeps them apart under the point-key dedup.
#[test]
fn two_unknown_heads_in_a_pipe_are_not_deduped() {
    let src = "s = shape {\n  part p = 1 |> nope(2) |> nope(3)\n}";
    let prog = parse(src).expect("parses");
    let diags = sem::check(&prog);
    let unknown: Vec<_> = diags
        .iter()
        .filter(|d| d.code == "E-NAME" && d.msg.contains("unknown operator or function 'nope'"))
        .collect();
    assert_eq!(
        unknown.len(),
        2,
        "two distinct `nope` call sites must each report (distinct spans)"
    );
    // each points at a real `nope` occurrence.
    for d in &unknown {
        let (s, e) = (d.span.start as usize, d.span.end as usize);
        assert_eq!(&src[s..e], "nope");
    }
    // and their spans differ (the whole point of not collapsing).
    assert_ne!(unknown[0].span.start, unknown[1].span.start);
}

/// The idle_beacon-style re-inference (an expression inferred twice — here a
/// group functor-map preamble re-infers the same operand) emits its E-NAME just
/// ONCE: the re-inferred node carries the same span both times, so the dedup
/// collapses the exact duplicate. Uses the committed corpus twin.
#[test]
fn reinferred_duplicate_ename_is_deduped_once() {
    let dir = manifest_dir().join("tests/corpus");
    let src = fs::read_to_string(dir.join("eval__programs__idle_beacon.aitna"))
        .expect("idle_beacon corpus twin present");
    let prog = parse(&src).expect("parses");
    // `check_in` with the (flat) corpus dir as import root: `import "lib/idles"`
    // has no twin there, so `fx` binds an empty export surface and `fx.breathe`
    // resolves to a module-member E-NAME — inferred twice (the group/animate
    // preamble re-infers the operand), so the dedup must leave exactly one.
    let n = sem::check_in(&prog, &dir)
        .iter()
        .filter(|d| d.code == "E-NAME" && d.msg.contains("breathe"))
        .count();
    assert_eq!(n, 1, "the re-inferred module-member E-NAME must appear once");
}

/// Two like-kind slide joints each report their own W-DOF-UNITS (per-joint span),
/// rather than collapsing to one under the shared message.
#[test]
fn two_slide_joints_each_report_dof_units() {
    let src = "s = shape {\n  \
        part rail = cyl(1, 4)\n  \
        joint a = slide rail by:(0,0,1)\n  \
        joint b = slide rail by:(0,0,1)\n}";
    assert_eq!(
        count_code(src, "W-DOF-UNITS"),
        2,
        "each slide joint's units nudge is a distinct site"
    );
}
