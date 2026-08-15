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

**AUDITED 2026-08-14** (read-only survey over `rust/aitna-cli/src/main.rs`,
`rust/aitna-wasm/src/lib.rs`, `aitna/bpy/{render,transpile}.py`,
`ide/src/main.js`). Headline: the whole authoring loop —
compile / check / realize / pose / outline / probe / the 18 rewrites /
structured edits / face-paint synthesis — is client-side TODAY
(`ide/src/main.js` `SERVER_MODES` is the empty set). The gaps are few
and named:

| # | Gap | Disposition |
|---|---|---|
| 1 | S-* style lint tier: the wasm `check(src, styles)` arg exists and is plumbed through the worker, but the app never sends it and no UI toggle exists | **SHIP** — cheap: a UI control + thread `styles` through recompile |
| 2 | 12 of 16 B-* review codes are Blender-only. NOT an IDE gap: the native Rust CLI lacks the same 12 (`review.rs` carries only B-EMPTY/B-FLOAT/B-ZFIGHT/B-SEAT-APPROX). The IDE tier selector shows "animation"/"mechanism" but degrades to a "needs the analysis service" pill | **DEFER-WITH-REASON** + a follow-up per-code triage: the contact-family codes (B-CLASH, B-OVERLAP, B-LOOSE) look portable by the same exact-geometry recipe as B-FLOAT/B-ZFIGHT; the UV/finish codes (B-SEAM, B-FINISH-*, B-DECAL-DIST-CYL) need their own assessment. **INTERIM SHIPPED 2026-08-15**: `ide/src/main.js` (`applyLintTierAvailability`, `detectService`) disables the "animation"/"mechanism" options in both the desktop and mobile tier selectors whenever no service answers, with a title explaining why; a tier persisted from an earlier service-backed session is dropped back to "standard" once absence is confirmed. The four portable codes (`standard` tier) stay fully functional client-side. The permanently-degraded pill path (`physicalReviewUnavailable` in `rebuildMeshes`) is left in place only for the mid-session service-loss edge case, not as the steady-state serverless experience. **TRIAGE DONE 2026-08-15** — see "Part A row 2 — the B-code portability triage" below. All 12 are portable; none needs Blender. The triage corrects one thing in this row: the gap is not confined to the two upper tiers. The DEFAULT (standard) tier is also incomplete, because it owes B-CARRY, B-SEAT, B-FINISH-EMPTY, B-FINISH-AMBIGUOUS and B-DECAL-DIST-CYL, and the IDE path owes B-DROP |
| 3 | No image export at all in the IDE (the reference's headline artifact is `transpile.py` → studio-lit PNG / animated GIF via Blender) | **SHIP** a canvas-capture screenshot button (`canvas.toBlob`, no Rust work) and a client-side GIF capture of the animation loop; **DEFER** studio-render fidelity (structurally needs Blender) |
| 4 | Docs bundle carries 2 of 8 spec files | **SHIP** — one-line additions to `sync-docs.mjs` |
| 5 | Examples: 8 curated single-file assets vs the ~300-file corpus; `import`-based assets deferred with the bundle's `lib/` question | **DEFER** — deliberate curation, already tracked as the prior plan's Q4 |

**Reverse gaps — the IDE EXCEEDS the CLI/reference; do not "fix" these
into parity by removal:** live 3D preview with pose/animation scrubbing,
gizmo direct modelling, share-by-URL, browser workspace persistence,
profile-aware GLB export (the CLI has no GLB verb at all), and
face-paint synthesis with no Blender dependency.

Also noted: the agent-chat side panel already exists in the UI as an
honest stub ("— agent not connected —") — that is Part B's landing
site. And `agent-plans/2026-08-08-static-serverless-ide.md` has a stale
HEADER (it says Parts 9–14 are unratified; the body records them
SHIPPED) — fix that header when next touching the file.

"Full parity" for launch = rows 1, 3 (screenshot + GIF capture), and 4
land, and row 2's tier selector stops advertising tiers the build
cannot grade.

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

3. **ChatGPT subscription (Codex OAuth) — VIABLE, spike required.**
   OpenAI's position since 2026-04 is explicit: "We want people to be
   able to use Codex, and their ChatGPT subscription, wherever they
   like." Third-party tools run the Codex device-auth flow and draw on
   the user's plan quota. The open question for THIS design is
   browser-origin completion: device auth polls a token endpoint, and a
   static page can finish it only if those endpoints permit CORS. Spike
   it; if CORS refuses, ship the copy-paste device-code step rather
   than a relay (a relay bends the no-infra rule).

4. **WebMCP (`navigator.modelContext`) — ADOPT EARLY, DORMANT.** The
   W3C proposal lets the PAGE declare callable tools to an agent that
   runs in the visitor's browser — the visitor brings their whole
   agent, subscription included, and the IDE needs no credential at
   all. Status 2026-08: Chrome origin trial only, and NO mainstream
   agent client calls `modelContext` tools yet (May 2026 audit). So it
   cannot be the launch path — but Part B already defines the IDE's
   tool schema, and WebMCP is a second registration of the SAME schema
   behind feature detection. Ship it dormant; when an agent client
   lights up, the IDE is the demo the standard was invented for.

**Deferred, shape RATIFIED (2026-08-14) — the Anthropic Connectors
Directory as a DUMB-PIPE RELAY.** A directory listing is a hosted
remote MCP server (works across claude.ai / Desktop / Code, gets
usage-ranked in-chat suggestions). The hosted part is a ROUTER, not a
service: the IDE session opens an outbound WebSocket and registers
under the design's unique identifier; the relay's MCP tools forward
each call down the socket; the BROWSER executes it (wasm
compile/check/edit, canvas capture for renders) and the result routes
back. The server compiles nothing, renders nothing, stores nothing —
it moves text and images. Per-session routing of this shape is the
Worker + Durable Object sweet spot, near-zero cost until usage is
real.

Design pins: the tool schema is the SAME Part B schema (third
transport, after the in-page loop and WebMCP). The identifier doubles
as the pairing key now (short-lived, single-use, unguessable, shown in
the IDE and pasted into claude.ai) and the account-backed handle when
cloud save exists; OAuth arrives with accounts. The IDE shows a
visible "agent connected" indicator while paired. Constraint: the pipe
is live only while the tab is open — "drive my IDE" works, "work while
I am away" waits for the cloud-save era. The parity checklist's canvas
screenshot (gap 3) is the same capability the relay's render tool
reads. Sequenced AFTER launch; submission requires a Team/Enterprise
org.

**Recorded so it is not re-litigated:** the providers SPLIT on
subscription access in 2026. OpenAI sanctions third-party use of a
ChatGPT plan through the Codex flow (connector 3). Anthropic cut off
third-party use of Claude Code OAuth tokens, so a claude.ai
subscription has no sanctioned path — Anthropic access is API key only
(connector 1) until that changes.

## Part D — launch hygiene

- Keys live in browser storage behind an explicit opt-in; the page
  works fully without one (the IDE stays useful credential-free).
- The agent loop's system prompt and tool schema are part of the open
  tree like everything else.
- The shrinking-contact explainer
  ([2026-08-14-joint-seat-and-travel.md](2026-08-14-joint-seat-and-travel.md))
  and the seating-depth page are the launch demo pages; the agent loop
  is what makes their claim self-evident.

## Part E — the desktop app (Tauri packaging)

Ship the same IDE as an installable desktop application via Tauri (in
the public tree, alongside `ide/`). The fit is structural: the app
payload is the static browser bundle unchanged, and Tauri's shell is
Rust — the toolchain the repo already carries. One codebase, two
distributions; the web IDE stays the canonical build and the desktop
app wraps it.

What the desktop shell ADDS (each behind capability detection, so the
web build keeps working identically):

- **Real files.** Native open/save of `.aitna` on disk replaces
  browser-storage-only persistence; a designs folder becomes a real
  directory the CLI and the IDE share.
- **A cleaner connector story.** No CORS constraints (native HTTP from
  the shell), and the Codex device-auth flow completes the way it was
  designed to — as a local app. The connector spike's browser-origin
  question does not exist here.
- **Native core, optional.** The webview can keep calling `aitna-wasm`,
  or Tauri commands can route to `aitna-core` natively for large
  assets. Start with wasm-only (zero divergence); measure before
  adding the native path.

Constraints: no desktop-only FEATURES — anything the shell enables
must degrade gracefully on the web, or it splits the product. Releases
ride the repo's CI (Tauri builds Linux/macOS/Windows from one config).
Sequenced with launch, not gating it: the web IDE is the launch
artifact; the installer is the follow-on.

## Part F — the staged preview (preview-export / high-quality mode)

The work viewport stays fast and simply shaded. A second mode answers
"what does the ARTIFACT look like": it takes the REAL export bytes —
`realize_glb` for the selected consumer profile — loads them back with
`GLTFLoader`, and stages them in a lit scene. What the user sees is
byte-for-byte what a consumer engine receives, so the mode is a beauty
view AND an end-to-end export test in one. Animation plays from the
GLB's OWN exported clips (`AnimationMixer`), not the live channel loop
— a second live-vs-artifact comparison view.

Staging, all stock three.js, self-contained under the CSP: procedural
`RoomEnvironment` → `PMREMGenerator` for IBL (no external HDR), a
shadow-mapped key light, a ground plane with soft contact shadow, ACES
filmic tone mapping. No new dependencies, no infra.

Composes: the screenshot/GIF capture buttons pointed at this scene
produce presentation-quality stills and turntables (the gallery/launch
render path); the target-consumer-profiles plan supplies the profile
selector; the soft-tissue tier later uses this mode to judge the LBS
export skin against the raymarched work view.

## Open questions

- Which models are named in the picker at launch, and what the default
  effort/turn budget is.
- Whether the agent loop ships with a curated task library ("add a
  hinge to this asset") or free-form prompt only.
- Where the parity audit draws the SHIP line for the review ladder
  (B-tier advisories in the browser need the geometry goldens story
  thought through — the ladder grades against Blender bakes the browser
  cannot run).
