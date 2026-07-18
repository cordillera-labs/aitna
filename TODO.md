# Aitna — TODO / Deferred Improvements

Small, deliberately-deferred improvements that aren't bugs. Each is safe to skip;
none blocks the port. Larger design threads live in `spec/` (see the `DEFERRED`
sections); surprising *current* behavior lives in `RESEARCH.md`.

---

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
