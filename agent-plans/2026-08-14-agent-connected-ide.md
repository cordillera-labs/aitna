# The agent-connected IDE — the public-launch gate

**Status: DIRECTION RATIFIED (2026-08-14, Alex), parts unratified until
surveyed.** The public launch waits on two things: the web IDE at FULL
PARITY with the CLI surface, and a SELF-SERVE agent connection so a
visitor can drive the IDE with their own model credential. Everything
stays fully client-side — static hosting, no server infrastructure. The
whole tree, IDE included, ships open under the repo's dual license.

Successor to [2026-08-08-static-serverless-ide.md](2026-08-08-static-serverless-ide.md)
(Parts 1–13 SHIPPED: compile/realize/pose over `aitna-wasm`, browser
storage, bundled examples and reference docs, `.aitna`/`.glb` export,
share links, `outline`, `probe`, the 18 rewrites, checker-gated
structured edits, face-paint synthesis).

## Part A — the parity audit (FIRST; read-only; gates everything)

Measure, do not guess: enumerate what the CLI and the Python reference
expose that the browser IDE does not. Sources of truth: the CLI's
command surface, the render/transpile entry points, the review ladder,
the eval harness verbs, the IDE's endpoint list. Output: a checklist in
this file, each row marked SHIP / DEFER-WITH-REASON. "Full parity" for
launch means every SHIP row lands.

## Part B — the client-side agent loop

A plain tool-use loop in the browser. The tool schema is the IDE's
existing Rust endpoint surface: compile, realize, pose, `outline`,
`probe`, the rewrites, checker-gated structured edits. The checker and
the lint advisories are the grading signal — the loop is the same
write → check → advisory-names-the-line → edit → re-check cycle the
eval rounds run, in the visitor's tab. The bundled cheatsheet is the
system-prompt substrate (it already ships in the bundle).

Guardrails: a per-turn token ceiling, a visible running spend estimate,
a hard stop the user sets. The loop must be interruptible at every tool
boundary.

## Part C — the credential connector

Two connector kinds, both keys-in-browser-storage-only, never sent
anywhere except the provider:

1. **Anthropic direct.** The API permits browser-origin calls behind an
   explicit opt-in header (`anthropic-dangerous-direct-browser-access`).
   The user pastes an API key.
2. **OpenAI-compatible base URL + key.** One connector covers OpenAI,
   OpenRouter, and LOCAL models — Ollama and LM Studio expose
   OpenAI-compatible endpoints on localhost, so a local model drives the
   IDE with no credential at all.

**Recorded so it is not re-litigated:** consumer SUBSCRIPTIONS
(claude.ai, ChatGPT Plus) have NO sanctioned third-party client-side
path today — no OAuth for external apps, and product-scoped tokens are
off-limits by the providers' terms. The launch scope is API key or
local model. If a provider ships consumer OAuth, the connector slot in
this design takes it; watch for that, do not build for it.

## Part D — launch hygiene

- Keys live in browser storage behind an explicit opt-in; the page
  works fully without one (the IDE stays useful credential-free).
- The agent loop's system prompt and tool schema are part of the open
  tree like everything else.
- The shrinking-contact explainer
  ([2026-08-14-joint-seat-and-travel.md](2026-08-14-joint-seat-and-travel.md))
  and the seating-depth page are the launch demo pages; the agent loop
  is what makes their claim self-evident.

## Open questions

- Which models are named in the picker at launch, and what the default
  effort/turn budget is.
- Whether the agent loop ships with a curated task library ("add a
  hinge to this asset") or free-form prompt only.
- Where the parity audit draws the SHIP line for the review ladder
  (B-tier advisories in the browser need the geometry goldens story
  thought through — the ladder grades against Blender bakes the browser
  cannot run).
