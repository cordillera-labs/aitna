# Aitna subagent-authoring eval — process

A round answers one question: **can a capable agent author a correct Aitna asset
from the cheatsheet alone?** It is a test of the *language surface* (cheatsheet,
error messages, lints), not of any one agent. Every failure must become a
**generalized** fix — never an asset-specific patch.

The corpus is dual-purpose: it validates the surface AND every authored asset is
kept as **training data** (valid ones as positive examples; invalid ones tagged
with their failing codes, as a record of the gap). So each round must produce
*new* assets, not re-runs of old ones. That means every authored program must be
saved to `aitna/eval/programs/<name>.aitna`; a result that exists only in agent
chat output, `/tmp`, or a scratch buffer is not part of the corpus yet. Two
placement rules (both r44 findings): a brief's name must not collide with an
existing program (the author would overwrite it), and a program that grades
INVALID moves to `eval-rounds/<rN>/` at the repo root — everything under
`aitna/**/*.aitna` must parse for `grammar_freeze/oracle.py`.

## Principles

1. **Blind & cold.** Authors read ONLY `spec/aitna_cheatsheet.md`. No example
   `.aitna` files, no op-sem doc, no source, no validator/checker runs. One-shot,
   from understanding. This is what makes a failure mean "the cheatsheet is
   insufficient" rather than "the agent didn't try hard enough."
   **A subagent is not blind to the conversation.** Some harnesses copy the last
   message of the user into each subagent, and a message such as "I like the look of
   X" then answers the question of the round (r59 lost four results in this way). When
   the conversation names the expected answer, run the author as a separate session
   that receives only the prompt.
2. **Design-level briefs.** Describe the *asset* (what it is, what must articulate),
   never the *implementation* (don't name `@axis`, `frame`, `spin`, …). The point is
   to see whether the agent *discovers* the right construct.
3. **Generalized fixes only.** A fix is legitimate only if it would help an
   arbitrary unrelated asset: a cheatsheet clarification, a better error message, a
   new lint, a single-source consolidation. If a fix only helps this one asset, it
   is not a finding — it is cheating the eval.
4. **Validity is necessary, not sufficient.** The checker passing means the source
   is well-formed; it does NOT mean the asset renders or animates as intended. Two
   whole classes of bug only surface downstream:
   - *semantic* (valid but wrong): a transform channel that drops an axis, a `fn`
     used where a `shape` was needed, a cyl oriented with the wrong rotation.
   - *drift* (valid but un-runnable): a head the checker blesses but the evaluator
     never implemented (`plastic`, `arc`/`elbow`) — VALID source, EvalError at eval.
   **Always run new assets through an actual Blender build, not just the checker.**

## Steps

1. **Add briefs** to `assets.py` (`ASSETS` list): `(name, category, brief)`. Tag the
   round in a comment (e.g. `# ---- r9: <surface under test> ----`). Pick briefs whose
   *natural* construction exercises the surface you changed.
2. **Spawn blind authors** — one Sonnet subagent per brief, in parallel. Use the
   template in `prompts/author_template.md`. Each must write `programs/<name>.aitna`
   and return its program + any "where the cheatsheet left me guessing" notes (those
   notes are themselves findings). If the subagent responds with source text without
   persisting it, the orchestrator must save that exact one-shot source into
   `programs/<name>.aitna` before grading or rendering.
3. **Check:** `python -m aitna.eval.evaluate <round-label>` → appends per-asset rows
   to `results.jsonl` and a round table to `LOG.md`.
4. **Build:** render/build every new asset in Blender (the geo path), e.g.
   `blender --background --python-expr "..."` calling `render.build(nodes, {})`, or
   add a case to `bpy/test_geo.py`. Watch for `! part '…' skipped` (eval drift) and
   eyeball that pivots/axes land where intended. This step catches what (3) cannot.
5. **Analyze** both layers: validity (from the checker) AND semantics/drift (from the
   build + the agents' guessing-notes). Classify each miss as capability vs
   discoverability vs error-message vs drift.
6. **Fold failures into generalized fixes:** cheatsheet edits, clearer error
   messages, new lints (give the code a name + a LINT test in `run_tests.py`),
   single-source consolidations (e.g. `vocab.*_HEADS` with a drift guard in
   `test_vocab_single_source`). Add a regression test for each.
7. **Re-run the failures** with a FRESH cold author against the improved cheatsheet to
   confirm the fix closes the loop (then build again).
8. **Write it up** in `FINDINGS.md` (a `## Round` section): the table, the headline
   gap, and each generalized fix. Keep valid assets as corpus; keep invalid ones
   tagged. In either case, the saved `programs/<name>.aitna` file is the durable
   corpus artifact and should remain in git alongside the round.
9. **Keep suites green** (`python3 -m aitna.run_tests` + `blender --background --python aitna/bpy/test_geo.py`) and
   commit briefs + assets + fixes + tests + findings together.

## Conventions

- **Model:** Sonnet for authoring (the realistic "capable agent" bar). Opus reviews.
- **Tooling note:** orchestrate with Claude Code subagents (opencode is broken
  non-interactively here; see the project memory).
- **One round = new surface.** Don't re-grade old assets to inflate the percentage;
  the score that matters is on the briefs targeting what changed.
- **Authored `.aitna` assets are committed corpus.** New eval assets belong under
  `aitna/eval/programs/` and should be committed with the round; only renders stay
  local/gitignored.
- A brief that lands an asset which is valid but geometrically wrong is still a
  useful datum (a "valid ≠ correct" example) — note it; fix it only if the fix is
  generalizable (e.g. a cheatsheet orientation note), otherwise leave it tagged.
