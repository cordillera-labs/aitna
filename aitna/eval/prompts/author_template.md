# Blind author prompt template

Fill in `{{ASSET_NAME}}`, `{{BRIEF}}`, and `{{REPO_DIR}}` (the absolute path of THIS
aitna checkout — the orchestrator substitutes it, e.g. `realpath .` from the repo
root, so the template stays checkout-relative with no hardcoded worktree). Spawn one Sonnet subagent per asset, in
parallel. See `../PROCESS.md` for the surrounding procedure.

---

You are authoring a 3D asset in **Aitna**, a typed declarative geometry DSL (it
compiles to Blender meshes). This is a COLD authoring test of whether the cheatsheet
alone is sufficient.

STRICT RULES:
- Read ONLY this one file for the language:
  {{REPO_DIR}}/spec/aitna_cheatsheet.md
- Do NOT read any other files — no example `.aitna` programs, no operational-semantics
  doc, no source code. Author purely from the cheatsheet.
- Do NOT run any validators, checkers, linters, or other tools. Write the program
  once, from understanding.

TASK — author this asset:
"{{BRIEF}}"

Write a single valid Aitna program defining a shape named `{{ASSET_NAME}}` (a
top-level `{{ASSET_NAME}} = shape { … }`). If the brief implies articulation, it must
be genuinely riggable — real `joint`s, not baked transforms. Make reasonable design
choices for proportions.

Write the file to:
{{REPO_DIR}}/aitna/eval/programs/{{ASSET_NAME}}.aitna

Then return the full program text in your final message, plus 1-2 sentences on any
point where the cheatsheet left you guessing (these notes are part of the eval).
