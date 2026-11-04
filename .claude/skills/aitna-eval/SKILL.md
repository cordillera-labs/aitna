---
name: aitna-eval
description: "Run the Aitna subagent-authoring eval — the canonical, repeatable process for validating any change to the Aitna language surface (cheatsheet, lints, error messages, a new feature) by having COLD, BLIND Sonnet authors write assets from the cheatsheet alone. Use this instead of ad-hoc one-off agent evals; it enforces the cold-one-shot signal, the logging, the Blender build, generalized-fixes-only, and the FINDINGS write-up that an ad-hoc run skips."
---

> **Triggers:** run an Aitna eval, eval the cheatsheet, blind-author eval, eval round,
> validate an Aitna feature/lint/error message, test whether agents can author X from the
> cheatsheet, surface-under-test eval, rN round. Also use this PROACTIVELY whenever you
> change the Aitna language surface (cheatsheet, a new construct, a lint, an error message)
> — that change is not done until a round has validated it.

# Aitna authoring eval — the canonical process

This skill makes the Aitna eval **repeatable and correct by default**. There is a real
harness and a written process; an agent improving the language MUST run a round through it
rather than spawning a few one-off authoring agents. (That ad-hoc shortcut silently drops
the cold-one-shot signal, the logging, and the write-up — the very things the eval exists
to produce.)

A round answers ONE question: **can a capable agent author a correct Aitna asset from the
cheatsheet ALONE?** It is a test of the *language surface* (cheatsheet, errors, lints), not
of any one agent. Every failure becomes a **generalized** fix — never an asset-specific
patch. Authored assets are kept as **training-data corpus** (valid = positive examples;
invalid = tagged with their failing codes).

## Authoritative machinery (all in this repo)

Base dir: the aitna repo root (run commands from there). Ported 2026-08-01 from
the asset-forge skill's stale pre-split snapshot; this copy is the live one.

- `aitna/eval/PROCESS.md` — the full process (read it; this skill is the operator entry).
- `aitna/eval/assets.py` — the `ASSETS` list of `(name, category, brief)` briefs, tagged
  per round (`# ---- rN: <surface under test> ----`).
- `aitna/eval/prompts/author_template.md` — the exact COLD/BLIND author prompt.
- `aitna/eval/evaluate.py` — `python3 -m aitna.eval.evaluate rN [names…]` → appends `results.jsonl`
  + a round table to `LOG.md`. Pass the round's asset names to score just them
  (the programs dir also holds conformance fixtures; unbriefed files are skipped).
- `aitna/eval/programs/<name>.aitna` — where each author writes; the committed corpus.
- `aitna/eval/{results.jsonl, LOG.md, FINDINGS.md}` — the durable record.
- `spec/aitna_cheatsheet.md` — the ONLY thing authors may read.
- `python3 -m aitna.run_tests` and `blender --background --python aitna/bpy/test_geo.py` — keep green.

## The three non-negotiables (this is where ad-hoc evals go wrong)

1. **Authors are COLD, BLIND, and ONE-SHOT.** Each author subagent reads ONLY the
   cheatsheet, writes the program ONCE from understanding, and runs **no checker, no render,
   no tools**. *You* (the orchestrator) grade afterward. If an author iterates against the
   validator/renderer until it's clean, the result no longer measures the cheatsheet — it
   measures persistence. **Never let the author be the orchestrator.** (This is the exact
   mistake that motivated this skill.)
2. **Validity is necessary, not sufficient — always Blender-build AND view the render.**
   The checker passing means well-formed, NOT correct. Two bug classes only surface
   downstream: *semantic* (valid but wrong — a dropped transform axis, a `fn` where a `shape`
   was needed, a part seated in the wrong place) and *drift* (valid source the evaluator
   never implemented → `EvalError`/`! part skipped`). Build every new asset in Blender and
   **open the rendered image with your own vision** (`Read` the PNG/GIF) — a clean build is
   not a pass; only looking catches a part that builds but renders wrong.
3. **Generalized fixes ONLY.** A fix is legitimate only if it would help an arbitrary
   unrelated asset: a cheatsheet clarification, a better error message, a new lint, a
   single-source consolidation. An asset-specific patch is cheating the eval. A valid-but-
   geometrically-wrong asset is a useful datum — note it; fix only if generalizable.

## Steps

1. **Pick the surface under test** and add design-level briefs to `aitna/eval/assets.py`
   under a new round tag (`# ---- rN: <feature> ----`). A brief's asset name MUST NOT
   collide with an existing `aitna/eval/programs/*.aitna` — a blind author writes to
   that path and will OVERWRITE the committed asset (r44's `sensor_mast` did exactly
   this; check with `ls` first). Briefs describe the *asset* (what
   it is, what must articulate/mount/animate), NEVER the *implementation* — do not name the
   constructs (`@axis`, `on S`, `frame`, `spin`). The point is to see whether the author
   *discovers* the right construct. Pick briefs whose natural construction exercises what
   you changed. New assets each round — don't re-grade old ones to inflate the score.

2. **Spawn blind authors** — one **Sonnet** subagent per brief, in parallel (one message,
   multiple `Agent` calls with `model: sonnet`). Use `aitna/eval/prompts/author_template.md`
   verbatim, filling `{{ASSET_NAME}}` / `{{BRIEF}}` / `{{REPO_DIR}}` (the last =
   `realpath .` from the repo root, so authors get absolute paths with no hardcoded
   worktree). Each author MUST persist its result to
   `aitna/eval/programs/<name>.aitna`; if a subagent replies with source text instead of
   actually saving it, you must write that exact one-shot result into the corpus path
   before grading. The asset is not "done" when it exists only in chat output or `/tmp`.
   Return the program + "where the cheatsheet left me guessing" notes (those notes are
   themselves findings).

3. **Check + log:** `python3 -m aitna.eval.evaluate rN <the round's names>` → appends
   per-asset rows to `results.jsonl` and a round table to `LOG.md`.

4. **Build AND LOOK:** render every NEW asset in Blender, then **open each rendered image
   yourself (the `Read` tool — you can see images) and visually inspect the geometry against
   the brief's intent.** A successful build is NOT a pass — the moved-cylinder mount bug in
   the surface-mounting round built cleanly and only *looked* wrong (parts floating off the
   surface); nothing but viewing the render caught it. Render INTO the gitignored renders
   folder (kept locally for reuse, never committed — see Conventions), per asset:
   `blender -b -P aitna/bpy/render.py -- aitna/eval/programs/<name>.aitna aitna/eval/programs/renders/<name>.png --res 480`
   (add `--anim` and a `.gif` out for animated assets, then view the GIF). For each render
   check, with your own vision: parts seated/oriented where intended, pivots/axes correct,
   nothing floating, intersecting, mirrored, or missing; the animation actually moves the
   right DOF. Also watch the build log for `! part '…' skipped` (drift). Headless renders are
   SwiftShader/Workbench (~2 fps, flat-shaded) — judge geometry/placement, not final look. A
   part that builds valid but renders wrong is a first-class finding (the "valid ≠ correct"
   datum) — but note that a multi-part rig or a mounted array is SEPARATE parts by design, so
   distinguish "disconnected because the realizer failed" (a bug) from "disconnected because
   the author's placement/coupling math is loose" (corpus data — fix only if generalizable).

5. **Analyze both layers:** validity (checker) AND semantics/drift (build + the authors'
   guessing notes). Classify each miss: capability vs discoverability vs error-message vs
   drift.

6. **Fold failures into generalized fixes:** cheatsheet edits, clearer error messages, new
   lints (give the code a name + a LINT test in `aitna/run_tests.py`), single-source
   consolidations. Add a regression test for each.

7. **Re-run the failures** with a FRESH cold author against the improved cheatsheet to
   confirm the fix closes the loop — then build again.

8. **Write up** in `aitna/eval/FINDINGS.md` (a `## Round rN` section): the table, the
   headline gap, each generalized fix. VALID assets stay in `aitna/eval/programs/`
   (the corpus). INVALID ones move to `eval-rounds/<rN>/` at the repo ROOT, tagged by
   their codes in `results.jsonl` — `grammar_freeze/oracle.py` treats every
   `aitna/**/*.aitna` as must-parse corpus, so an invalid program must not live under
   `aitna/`. (r44 found this the hard way.)

9. **Keep suites green** (`python3 -m aitna.run_tests`) and commit briefs + assets + fixes +
   tests + findings **together**.

## Conventions

- **Models:** Sonnet authors (the realistic "capable agent" bar); Opus orchestrates/reviews.
- **Orchestrate with Claude Code subagents** (the `Agent` tool). opencode is broken
  non-interactively here.
- **Renders are KEPT LOCALLY but GITIGNORED.** Always write render outputs into
  `aitna/eval/programs/renders/` — the `.gitignore` ignores that folder's `*.png`/`*.gif`
  (only its `README.md` is tracked), so renders persist on disk for reuse (parts library,
  reference) but NEVER enter git history (they regenerate from the `.aitna`). Do NOT commit
  render binaries, and do NOT scatter them in `/tmp`. The `.aitna` sources, by contrast, ARE
  committed — they are the durable corpus. If an eval round produced a new asset, saving that
  `.aitna` into `aitna/eval/programs/` is mandatory, not optional cleanup. Headless renders are
  SwiftShader/Workbench (~2 fps, flat-shaded) — verify geometry, never judge final look.
- **One round = one new surface.** The score that matters is on the new briefs, not the
  re-graded whole corpus.

## Fix-loop rounds (testing LINT GUIDANCE, not authoring)

When the surface under test is a diagnostic's WORDING (especially improvement lints),
run the complementary protocol: give a COLD one-shot FIXER the cheatsheet + the flagged
program + the VERBATIM checker output (no tools), ask it to apply what the diagnostics
call for, then verify the fix mechanically (re-check → the lint must clear; build/pose →
the behavior must actually be right, measured, not eyeballed). The fixer's "was the text
actionable or did I guess?" note is the datum. A lint that fires correctly but doesn't
steer a cold agent to the right edit is only half shipped. (First run: r25's I-MOUNT on
the telescoping mast — passed; the loop also surfaced a shared wrong guess about slide
DOF units that became a cheatsheet fix.) Keep fixed programs as `<name>_v2.aitna` corpus.

## If you only do one thing right

Keep the author **cold, blind, one-shot**, then **Blender-build the result and LOOK at the
render with your own vision**. Everything else is bookkeeping; that separation — and actually
viewing the geometry — is the experiment.
