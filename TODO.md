# Aitna — TODO / Deferred Improvements

Small, deliberately-deferred improvements that aren't bugs. Each is safe to skip;
none blocks the port. Larger design threads live in `spec/` (see the `DEFERRED`
sections); surprising *current* behavior lives in `RESEARCH.md`.

---

## fuzz_sem: finish the ledger burndown — 2 decisions gate the last 14 codes

The `UNPORTED_CODES` ledger was reconciled 2026-07-21 (30 → 8 style codes + a
6-code `UNPORTED_HARD` blind-skip; see `RESEARCH.md`). Every non-style code is
ported and enforced by the differential now. Emptying the ledger + deleting the
filter (the Phase-2 end state) needs two calls, neither a "faithful port" chore:

1. **Style tier in the CLI oracle (S-*, 8 codes).** `aitna check --json` runs
   `sem::check_in` = styles OFF, so it never emits `S-*` while the reference runs
   `styles=["all"]`. Decision: should `check --json` gain a styled mode (e.g. a
   `--styles` flag, or always-on) so the differential can compare the tier?
   Prototyped: styling the CLI makes S-MAGIC + the 5 never-generated S- agree, but
   **S-NAMING (72/3000) and S-ANNOTATE (11) still diverge per-program** — those two
   ports need a real trigger/dedup fix first. A styled CLI also changes what the
   IDE/service surface would show (they run styles off today), so it is a check-
   CONTRACT decision, not just a flag.

2. **The E-NAME/E-SORT descent cascade (blocks the 6 E-PORT/E-REL codes).** Those
   6 emit + agree per-code but their programs also trip the pre-existing cascade
   (RESEARCH.md), so they stay blind-skipped. Un-skipping them (retiring
   `UNPORTED_HARD`) is blocked on reconciling that cascade — matching Python's
   per-use-site error-recovery recursion, partly the DECIDED `rust-more-exhaustive`
   divergence. Decide: close the reverse direction, or formalize it as accepted
   (bucket the Python-more cascade like `rust-more-exhaustive` is bucketed).

Neither was guessed; both surfaced with measurements (per-code agreement over 3k
seeds). Pick a direction on each and the ledger empties.

## checker: statically-constant domain error → a loud diagnostic (not a silent skip)

**Today.** The rest-environment scalar folder (`_scalar_folder`, checker.py 2352;
Rust `scalar_fold` + `math1_eval`/`math2_eval` in `rust/aitna-core/src/sem.rs`)
maps a math-fn domain error to `None`: `sqrt(-1)`, `asin(2)`, `acos(2)`, `mod(x, 0)`,
`x / 0`. In Python it's a caught `ValueError`/`ZeroDivisionError`; in Rust the native
op yields `NaN`/we guard the divisor, both mapped to `None`. `None` means "the
folder can't reduce this to a real literal → skip." That is CORRECT and must stay:
the folder is best-effort and silent by contract, so no lint fires on a value it
can't compute.

**The gap.** When the arguments are **statically constant** — a literal `sqrt(-1)`
or `mod(2, 0)` written directly in source — the program provably evaluates a
real-valued math fn outside its domain. That's an authoring error the checker could
flag LOUDLY (a new `E-DOMAIN`-style diagnostic) instead of silently folding to
`None`. It is NOT a request for complex numbers — Aitna is real-valued geometry;
the point is to catch the mistake at check time rather than let it surface as a
build-time `NaN`/crash.

**Why deferred, not now.** It's a *new* diagnostic (its own row + corpus footprint +
boundary/unit fixtures + the Python↔Rust oracle regen), orthogonal to the folder
port. Keep the current `NaN → None` fold behavior; add the diagnostic as a separate
slice.

**Design notes when picking it up.**
- Fire only when every argument folds to a constant (reuse the folder), so a
  runtime-varying `sqrt(param)` stays silent — the checker can't know the param's
  value, and clamping/handling is the backend's job.
- Cover: `sqrt`/`asin`/`acos` domain, `mod(_, 0)`, `_ / 0` in a constant context.
- Decide placement: a dedicated pass, or fold the check into wherever constant
  math expressions are already validated. It must NOT live inside `_scalar_folder`
  itself — that stays silent/best-effort.
- Then the folder's `None`-on-domain-error becomes unreachable for constant args
  (they error first) and remains the right answer for non-constant ones.

## language: eval `deg`-as-constant and/or a degree literal for angle ergonomics (LOW)

**Today.** `deg` is a MATH1 function = `math.radians` (`deg(90)` → radians). It
reads as a unit tag ("90 degrees") and the corpus/naming-evals confirm agents use
it correctly, so this is NOT a bug and NOT urgent. Do NOT rename to `rad()` — the
internal unit is already radians, so `rad(90)` would mean "90 radians" = identity =
useless.

**Idea to test later.** Two additive ergonomics options, worth a small eval to see
which reads best to authoring agents before committing:
- **`deg` as a CONSTANT** `π/180`, so `90 * deg` reads as "90 degree-units,"
  composes with any arithmetic, and has no function-direction ambiguity. Could
  coexist with the `deg(...)` call form during a transition.
- **a degree literal** — `90°` (unicode-forward, fits the √/ϖ/ℯ house style) and/or
  an ASCII twin (`90deg`), lexed like the `20%` ratio literal.

**How to evaluate.** Run a naming/discoverability eval (weaker model, per the eval
convention) authoring angle-heavy assets under each spelling; pick by which one
agents reach for and get right cold. Keep whichever wins additive — don't remove
`deg(...)` without a corpus migration.

**Why low priority.** Pure ergonomics; the current `deg()` is correct and
understood. No correctness or port impact.

## rust: port the top-level / `run` rows (outside `check_shape`) — DONE (audited 2026-07-21)

Audit outcome: the top-level `run` dispatch was **already ported** — order-independence
pre-bind, `_reserved_bind`, `_walk_range_chains`, import resolution + recursion +
export-surface/rig-manifest recording, and the ShapeDef/FnStmt/LetStmt/ImportStmt
arms all had parity. Two reference rows in `run`'s dispatch were NOT genuine gaps:

- **Bare top-level `ExprStmt` (`check_bare` + `infer`)** — a deliberate frozen-grammar
  REJECT, not a port gap. `grammar_peg.py`'s `p_toplevel` accepts only
  import/fn/let/shape/`NAME=expr`; a naked top-level expression parses to a located
  `E-PARSE`, matching the Rust parser. The pre-freeze Python reference parser still
  accepts it as an `ExprStmt` (an outlier the freeze dropped). Do NOT port it. Pinned
  by an oracle NEGATIVE (`bare top-level expr`) and documented in `RESEARCH.md`.

- **fn bound-as-value carried `Any` instead of `ann_type(ret)`** — the one real gap
  (reachable but corpus-invisible: a fn referenced by NAME, not called). Fixed at all
  three bind sites in `sem.rs` (top-level `run` pre-bind, shape `prebind_member`, and
  the `walk_member` fn re-bind) via a faithful `ann_type` port, so `fn mk(): Solid = …`
  then `let s: Path = mk` is `E-SORT` at both scopes, exactly as the reference reports.
  Pinned by `sem_cases/fn_value_ret_sort_{toplevel,inshape}`.

The reject-path top-level finding (unclassified parse reject) was already closed —
parse rejects emit a located `E-PARSE`; re-verified during this audit.

## test: add a Python↔Rust IMPORT differential to the gate battery — DONE (2026-07-21)

Built `grammar_freeze/import_equiv.py` + the Rust-side subprocess gate
`rust/aitna-cli/tests/import_equiv_gate.rs` (clones `same_source_gate.rs`, skips
when python3/grammar_freeze is unavailable). For EVERY corpus file it compares the
importer-facing SURFACE the Python reference computes against the new
`aitna module-info --json` emit: the TYPED export map (`export_types`, member →
canonical Type) and the drivable authoring signatures (`shape_sigs` = params +
INDEPENDENT joint DOFs of SURVIVING joints). The reference reads the original tree;
the Rust CLI reads a post-freeze twin the harness MATERIALIZES ON THE FLY into a
tempdir (real subdirs preserved so `import "lib/x"` resolves) — it does NOT depend
on `corpus_postfreeze/`. Whole-corpus, one batch subprocess, ~3 s, always-on. An
empty allow-list ledger (à la `fuzz_sem.UNPORTED_CODES`) means a real divergence
turns it red.

It caught THREE real pre-existing divergences on first run, all now fixed in
`sem.rs` (faithful to the reference): (1) `shape_drivable` included COUPLED DOFs
(`-> a = rock`) and non-surviving joints — so an imported/local instance could
drive a coupled DOF where the reference reports E-NAME; (2) member-access easing
presets (`sine.inOut`, `quad.out`) inferred `Any` not `Ease` (`infer_field`
missing the §9 variant view); (3) a non-uniform `scale` did not drop the `Field`
facet. See `RESEARCH.md` (module-info envelope is load-bearing; flattened corpus
twin can't resolve imports) and `DEFERRED.md` (rig-manifest comparison).

Housekeeping (NOT part of this task): `corpus_postfreeze/` is stale — it has 2
false `import_check.py` mismatches (`harbor_crane` + one more) because a codemod
wasn't re-applied. Regenerate it with `python3 grammar_freeze/apply_codemod.py` so
`import_check.py` is green again. (The new `import_equiv` gate is unaffected — it
materializes its own twin.)

## geometry (charted markings §9): topology and cone-development layers

Two of the not-yet-built charted-markings sub-features are plain implementation
work (no external blocker):
- **topology layer** — `closed` / `stroke` / nonzero `fill` (needs a 2-D offsetter).
- **cone sector-development** and doubly-curved decals.
(The third, `text`, is BLOCKED on a font backend — see DEFERRED.md.)

## visual: GPU/EEVEE confirmation pass for the travelling-trace glow

The edge-swept travelling-emissive trace (`flow:`/`flow_width:`) is verified
STRUCTURALLY only (node graph + keyframes). EEVEE hangs on this box's software GL,
so the actual glow/scroll needs a GPU/EEVEE pass to visually confirm. Same
constraint applies to any emission-strength visual check.
