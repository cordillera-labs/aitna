# The static, serverless web IDE

**Status: PARTS 1 TO 10 SHIPPED (2026-08-09) — the page compiles, realizes and
poses in the browser; export, share-by-URL and the bundled docs panel land; and
three span-driven endpoints are ported. Parts 12 to 13 SURVEYED,
UNRATIFIED.**
This file records the survey and a proposed build order. Two of Part 7's design
choices (Q6, Q9) are IMPLEMENTED as documented judgement calls, not ratified —
see the entries below and `DECISIONS.md`. The DIRECTION is ratified —
`DECISIONS.md`, "Deployment target: a self-contained web IDE (client compiles +
realizes + renders)" says the browser does all compile, realize and render and
the server is "accounts/collab only". This plan says what stands between the
current build and that end state, with the evidence.

Retirement: each Part retires into `DECISIONS.md` (ratified) or `DEFERRED.md`
(parked). Move the file to `agent-plans/completed/` when the build steps ship.

## What shipped (2026-08-08)

Parts 1 to 5 landed together. After them **nothing on the IDE's interactive path
calls the Python service**: the page serves statically, and a visitor can open an
example, edit it, check it, rebuild its geometry, pose every joint DOF, and save
to browser storage with no server process anywhere. `ide/test/static-smoke.mjs`
drives exactly that sequence against `python3 -m http.server` and asserts it.

| Part | Status | Where it landed |
|---|---|---|
| **1 · Rebuild discipline** | **SHIPPED** | `build-wasm.sh` unchanged; the GUARDS are new — `ide/test/wasm-smoke.mjs` asserts `version()` and `realize_glb_with_overlays.length === 6` first, and `main.js::loadCore` states `stale wasm bundle` in the build pill on a mismatch. `ide/README.md` carries the two-step build order. The live bug is fixed: the profile parameter now reaches the export. |
| **2 · Storage seam** | **SHIPPED** | `ide/src/workspace.js` — five async functions over `localStorage`, plus `freeName`, `usage`, `onExternalChange`. Autosave on the compile debounce, `visibilitychange` and `beforeunload`; `Ctrl-S` became EXPORT; collisions suffix; the site-data warning sits beside the file list. `DECISIONS.md` holds the ruling. |
| **3 · Bundled examples** | **SHIPPED (set PROVISIONAL)** | `ide/tools/sync-examples.mjs` holds the set in ONE table and copies into `ide/src/examples/`; `examples/index.js` inlines them with `import.meta.glob`. `npm run check-examples` fails on drift. No thumbnails — Q5 is unruled. |
| **4 · Client-side check** | **SHIPPED** | `sem::check_full` + `sem::RigHandle`/`RigIface` grown to the reference's fields; the wasm envelope now carries `shapes` and `rigs`. Graded by `rust/aitna-core/tests/ide_envelope_equiv.rs`. |
| **5 · Client-side IR and tracks** | **SHIPPED** | New exports `ir_wire` and `channel_tracks` over `aitna_core::ide::ir_envelope` and `aitna_core::anim::channel_tracks`; `geo_hash` and `_structured_drops` ported into `aitna-core::ide` (in RUST, not JS — Q1's general rule), with `hash.rs` and `pyjson::dumps_compact` behind them. |
| **6 · Export `.aitna`/`.glb`** | **SHIPPED** | `#export-glb-btn` in `main.js`; `core-worker.js` now passes `review.target` through. `ide/test/static-smoke.mjs`. |
| **7 · Share by URL** | **SHIPPED** | New `ide/src/share.js` + share modal in `main.js`. `ide/test/share-roundtrip.mjs` (new) + `static-smoke.mjs`. |
| **8 · Docs panel bundled** | **SHIPPED** | New `ide/src/docs/` + `ide/tools/sync-docs.mjs`. `static-smoke.mjs`. |
| **9 · Outline in Rust** | **SHIPPED** | `rust/aitna-core/src/outline.rs` + the `outline(src)` wasm export and compile-worker call site. `ast.rs` did NOT need to carry spans — the parse tree already does; see `DECISIONS.md`, "The serialized AST stays span-free; a span consumer is a Rust module". `ide_envelope_equiv` grew an `outline` arm, graded on all 306 parsing corpus assets. Measured wasm cost, same host and same session, `wasm-opt` skipped on both sides (binaryen 108): raw 4,019,668 B → 4,047,029 B (+27,361), brotli 890,592 B → 895,489 B (+4,897). |
| **10 · Probe in Rust** | **SHIPPED** | `rust/aitna-core/src/probe.rs` + the `probe(src, line, col)` wasm export. The compile worker now serves hover annotations without a Python service. The differential gate compares every parsed numeric literal across the corpus against `rewrite.probe_literal`, including negative spans, vector components, clause chains and `@apply` heads. The generated-bundle smoke pins both a successful probe and `{probe:null}` for a malformed buffer. |
| **11 · Rewrite engine in Rust** | **SHIPPED** | `rust/aitna-core/src/rewrite.rs` + `rewrite(src, op, body)` own all 18 span-exact direct-modelling routes. `rewrite_equiv` compares every route's corpus refusal path plus one success case per route with Python; the static and interactive smokes cover the browser boundary. |
| **12 · `edit.py` in Rust** | **SHIPPED** | `rust/aitna-core/src/edit.rs` + `edit(src, op, body)` own all five checker-gated structured edits: finish upsert, replacement, operand naming, surface naming, and deletion. `edit_equiv` compares complete successful Python envelopes and paired refusals. The compile worker serves the route without a service; static smoke authors a finish through it. |

Two findings the Part 1–5 build produced are filed rather than left here: a
stale wasm bundle drops arguments silently, and the Rust compile has no
`source_root` so an imported `source_ref.path` comes back absolute
(`RESEARCH.md`; the second also has a `TECH_DEBT.md` exit). Parts 6–8 surfaced
two more, both dead code from Part 5's worker refactor rather than new bugs:
`Mod-s` called an undefined `saveFile`, and two `__ideTest` hooks referenced
globals Part 5 had already replaced. Neither had a smoke covering it.

Measured page weight after Parts 1–5: **5,151,831 B raw, 1,160,604 B brotli**,
against the 5,057,061 / 1,139,432 measured below. The wasm grew 62,674 B raw /
11,575 B brotli for the three new exports and the digest; the app chunk grew
29,842 B raw / 9,029 B brotli for the inlined examples and the new modules.

Measured page weight after Parts 6–8: **5,440,607 B raw, 1,260,413 B brotli**
— total DISTRIBUTABLE weight, everything a visitor could ever fetch. The two
bundled spec documents account for essentially all of the growth (277,674 B
raw / 96,409 B brotli combined) and neither is on the first-paint path: both
are lazy chunks (`import.meta.glob` without `eager: true`), fetched only the
first time a visitor opens that tab. Weight on the CRITICAL path — everything
before any panel opens — grew by about 11 kB raw / 3.4 kB brotli, from the
new export/share JS, essentially unchanged from Parts 1–5's number.

## The goal, as directed

- The IDE serves STATICALLY, with no server, so it can be shown online.
- A user's designs live in browser storage, or the user's own file system.
- Export offers `.aitna` source AND `.glb`, with the target consumer profile
  picked by the user at export time.
- Pre-made examples ship with the page.
- The server stores NOTHING a user authors. Server-side storage waits for
  accounts, which do not exist.
- Two deployment modes: host on the LAN now, serve statically online later.

## Where the build is today

The browser already carries the realizer. `ide/src/realize-worker.js` runs the
wasm-bindgen bundle in a Web Worker and calls `realize_glb_with_overlays`;
`ide/src/main.js:2181` uses the result and falls back to `/api/glb` only when
the worker answers `ok: false`. The wasm module also exports `check`,
`check_module`, `parse`, `ir_normalize`, `joint_worlds`, `part_worlds` and
`version`.

`ide/src/main.js` nonetheless calls the Python service on eleven endpoints:
`/api/files`, `/api/file`, `/api/check`, `/api/ir`, `/api/glb`, `/api/tracks`,
`/api/probe`, `/api/outline`, `/api/edit`, `/api/synthesize`, `/api/docs`. The
first call happens at start-up (`loadFileList`, `main.js:728`) and the second on
the first keystroke (`recompile` → `/api/check`, `main.js:872`). A static page
fails immediately.

### Correction to the endpoint count

The brief names nine endpoints. `ide/src/main.js` calls **eleven** distinct
routes, plus **seventeen** of the eighteen `POST /api/rewrite_*` routes. The
two the brief omits are `/api/files` (the workspace listing, the very first
call the page makes) and `/api/outline` (the structure tree, which the IDE also
uses as its SHAPE LIST at `main.js:3217`). The rewrite family is the largest
single dependency in the file and the plan must treat it as a first-class item,
not a detail — it is what direct modelling (the gizmo drags) writes with.

## 1 · Endpoint disposition

Legend for the disposition column:

- **A — in wasm, unwired.** The capability ships in the bundle today; only the
  IDE call site is wrong.
- **B — in the Rust core, needs a wasm export.** `aitna-core` computes it and a
  gate proves parity; a wasm-bindgen wrapper is the whole job.
- **C — browser-side equivalent.** No compiler involved; a bundled asset or a
  browser API replaces it.
- **D — absent from the port.** Nobody has written it in Rust. State the loss.

| # | Endpoint | What it does | What it needs | Disposition | Covering export / what is missing |
|---|---|---|---|---|---|
| 1 | `POST /api/check` | Parse + full semantic check → `{valid, parsed, shapes, rigs, diagnostics}` | Checker + the overlay workspace | **A** | `check` / `check_module` (`rust/aitna-wasm/src/lib.rs:157,178`). `check_envelope` (`lib.rs:86`) is documented as byte-identical to this handler. MISSING: the wasm envelope omits `shapes` and `rigs` (`lib.rs:100`); `sem::RigIface.handles` (`rust/aitna-core/src/sem.rs:404`) is private and not serde. The IDE reads shape names from `/api/outline`, so only `rigs` is a real gap. |
| 2 | `POST /api/ir` | Compile to the `aitna_ir` wire + `geo_hash` + `drops` | `ir.compile_ir` (`aitna/ir.py:356`), `asset_to_json` (`:1346`) | **B** | Rust PRODUCES the wire: `compile::compile_static_in_with_resolver` (`rust/aitna-core/src/compile.rs:1218`) → `ir::AssetIR::to_wire` (`ir.rs:257`), corpus-gated byte-exact by `grammar_freeze/ir_equiv_baseline.json` (pass 388, fail 0). `realize_glb` already calls it internally (`rust/aitna-wasm/src/realize.rs:285`) and throws the `AssetIR` away. MISSING: an `ir_wire(...)` export. `ir_normalize` only re-emits an existing wire — it cannot produce one. `geo_hash` and `_structured_drops` (`aitna/service.py:121,154`) are string work, portable to JS, but the hash must reproduce Python's `json.dumps(sort_keys=True)` canonicalization exactly or the mesh cache key drifts. |
| 3 | `POST /api/glb` | Warm-Blender mesh build, `geo_hash`-cached | Blender child (`aitna/bpy/ide_worker.py`) | **A** | `realize_glb_with_overlays` (`realize.rs:138`), already the preferred path (`main.js:2143`). Deleting the fallback also deletes the scratch-file write (`service.py:408`) — see §5. |
| 4 | `POST /api/tracks` | Per-channel DOF tables so the client can pose COUPLED joints without evaluating Aitna | Pure Python: `channel_tracks` (`service.py:209`) over `aitna/bpy/evaluator.py` — NO Blender | **B** | `anim::bake` (`rust/aitna-core/src/anim.rs:769`) does the same re-entrant sampling and is gated by `grammar_freeze/anim_equiv_baseline.json` (pass 579, fail 0). MISSING: a wasm export, plus a RESHAPE — `AnimBake` samples over animation phases and keys differently from the `{rig_key, samples, channels{domain, values, joints}}` envelope `main.js:915` consumes. |
| 5 | `POST /api/probe` | The numeric literal at (line, col) and its role — the hover dimension lines and the scrub gesture | Parse only: `rewrite.probe_literal` (`aitna/rewrite.py:610`) | **A** (was D) | SHIPPED 2026-08-09 (Part 10). `aitna_core::probe::probe_literal` + `probe(src, line, col)` reproduce the service envelope. A parse failure answers `{probe:null}`. `ide_envelope_equiv` grades every parsed numeric literal in the corpus. |
| 6 | `POST /api/outline` | The authored-structure tree, one node per source construct | Parse only: `aitna/outline.py:88` | **A** (was D) | SHIPPED 2026-08-08 (Part 9). `aitna_core::outline::build_outline` + the `outline(src)` wasm export, envelope-identical with `service.py::_outline` including the refusal arm. `ide_envelope_equiv` grades it against `aitna/outline.py` on all 306 parsing corpus assets. The IDE calls it through the compile worker. |
| 7 | `POST /api/edit` | Checker-gated structured source mutation — FIVE ops, not the three the docstring lists: `add_finish`, `replace`, `name_operand`, `name_surface`, `delete` (`service.py:336`) | `aitna/edit.py`, gated by `checker.check_text` (`edit.py:160`) | **D** | ABSENT. Nothing in `aitna-core` mutates source text at all. The GATE half is already in wasm (`check`); the indentation and section machinery (`edit.py:53-98`) is pure string work. This is a from-scratch port of one module. |
| 8 | `POST /api/synthesize` | Face-paint reverse lookup: a world hit → ranked meaning-based `finish` selectors | **Blender**: `run_synth` (`service.py:362`) → `aitna/bpy/synth.py`, which imports `bpy`/`mathutils` at module scope (`synth.py:22`) | **D** | ABSENT as a whole, but the primitives are strong: `select.rs` is the forward resolver and the documented port of `render.py`'s `_select_polys` (`select.rs:1-10,467-590`), with `finish.rs` and `realize.rs` beside it. A Rust `synthesize` is buildable from these and is the ONLY endpoint whose port REMOVES a Blender dependency rather than removing a server hop. CAVEAT: `select.rs`'s provenance id is STRUCTURAL, not positional (`select.rs:12-27`) — two identical subtrees at two source positions share one id in Rust and have two in Python, which directly affects the `span`/`suggest` the naming path returns. |
| 9 | `POST /api/rewrite_*` (18 routes, 17 used) | Span-exact literal rewrites: the gizmo drag writes back to the authored number | `aitna/rewrite.py` — 18 functions, a bijection with the 18 routes | **D** | ABSENT. No span splice, no literal-slot resolver, no source mutation anywhere in `aitna-core`. The INPUT contract is already intact: the wire's `*_source_ref` objects come from `compile.rs:81 source_ref_value` and are byte-exact with `ir.py`'s `_src`, which is exactly what `rewrite.py:130 _locate` consumes. Only the rewriter is missing: one shared span-splice engine plus 18 thin heads. |
| 10 | `GET /api/docs` | Serves two whitelisted spec markdown files (`service.py:94`) | Filesystem read | **C** | Bundle `spec/aitna_cheatsheet.md` and `spec/aitna_operational_semantics.md` as static assets and `fetch` them. 273 kB raw, 95 kB brotli for the pair. |
| 11 | `GET`/`PUT /api/file`, `GET /api/files` | The workspace: list, read, write | `os.walk`, `open`, the `_safe_rel` jail | **C** | Browser storage — §2. The overlay convention the wasm already uses (`overlays_json = {rel_path: source}` against a virtual `/ws` root: `lib.rs:189`, `realize.rs:157`) is the right substrate, and `getOverlays()` (`main.js:138`) already builds exactly that map. |

### What the static build loses, and whether that is acceptable

Dispositions A, B and C cover the whole COMPILE-EDIT-RENDER loop: type a
character, get diagnostics, get the IR, get controls and pose data, get a mesh.
That loop is the product. Everything in D is an AFFORDANCE on top of it.

| Lost capability | Effect on a showcase visitor | Verdict |
|---|---|---|
| `/api/outline` — the structure tree AND the shape list | The tree pane is empty; the IDE cannot offer "which shape to build". The realizer's own entry-point rule (file stem, else the last shape) still picks one, so the model still renders. | Acceptable for a first release ONLY if the tree pane hides itself rather than showing an error. Port early — it is parse-only and small. |
| `/api/probe` — hover dimension lines and number scrubbing | The Learnable-Programming affordance is gone. This is a signature feature of the IDE and the thing a visitor is most likely to discover by accident. | The most painful loss. Not a blocker for a first LAN milestone; it is a blocker for the online showcase being persuasive. |
| `/api/rewrite_*` — direct modelling | The gizmos cannot commit. Select still works, so the amber bbox and the source-span highlight survive; the drag does not. | Must be disabled visibly, not silently broken. A gizmo that moves and then snaps back is worse than no gizmo. |
| `/api/edit` — finish authoring and the naming path | No face painting, no "extract to let". | Acceptable to defer; it is a deep authoring feature, not a showcase one. |
| `/api/synthesize` — the selector candidates | The face-paint panel cannot open. It already needs Blender, so it is ALREADY unavailable on any deployment without a local Blender. | Acceptable. This is the least regression of the four, because it removes a capability the online audience was never going to have. |

The honest summary: a static build ships the compiler, the renderer and the
pose loop at full fidelity, and loses the direct-manipulation half of the
editor until the span-driven endpoints are ported.

### The cross-cutting blocker — CORRECTED 2026-08-08: there is no blocker

**The survey below misread the exclusion, and Part 9 proved it.** The spans are
already on the tree: `crate::parser` threads a real byte span onto every `Expr`
and every `Stmt`. `ast.rs:13-15` and `:154-156` exclude the span from the WIRE,
which matters only to a consumer outside the process. Route (a) — a Rust module
over the typed AST — needs no change to `ast.rs` at all, and `outline` shipped
without one. See `DECISIONS.md`, "The serialized AST stays span-free; a span
consumer is a Rust module". The two routes as originally surveyed:

- **(a) Implement in Rust, export finished results.** `outline`, `probe`,
  `rewrite`, `edit` each become a wasm export returning the same JSON envelope
  the Python handler returns. The IDE call sites change from `fetch` to a wasm
  call and nothing else. This preserves the `ast_parity` golden contract.
- **(b) Add an opt-in spanned AST emitter and implement in JS.** Cheaper per
  endpoint, but it puts four modules of authoring logic in JavaScript with no
  conformance gate against the Python reference, and the repo's whole test
  discipline is differential Python↔Rust. It would also need the new emitter
  gated so `ast_parity` does not break.

**Recommendation: (a).** The repo's gates are Python↔Rust differential gates
(`ir_equiv`, `anim_equiv`, `same_source_equiv`). A JavaScript implementation has
nothing to be graded against, and these are exactly the modules — span splices
into a user's source — where an ungraded divergence corrupts a buffer.

### One finding that needs fixing before anything else

**The checked-in wasm bundle predates the profile parameter.** The build in
`ide/src/wasm/` dates from 2026-08-06 00:38, before Part 1 of the profile plan
landed. Its `aitna_wasm.d.ts:106` declares
`realize_glb_with_overlays(src, path, params_json, overlays_json)` — FOUR
arguments. The current Rust export takes six
(`rust/aitna-wasm/src/realize.rs:138`: `+ clips_json, profile`), and
`realize-worker.js` already passes six. JavaScript discards the extra two
silently, so **the `#target-select` dropdown is inert against the committed
bundle** — every browser-built GLB is `generic` regardless of the selection.

Rebuilding fixes it. I rebuilt from source to confirm: `raw 3,956,994 B,
brotli 879,017 B`, which matches the profile plan's own measured 879,138 B, and
the rebuilt glue takes six arguments. `ide/src/wasm/` is gitignored, so this is
not a stale commit — it is a stale local artifact, and it means **the build
order for any deploy is `build-wasm.sh` FIRST, then `npm run build`.**

## 2 · The storage model

### What the IDE must persist

Three kinds of state, and they have different needs:

| State | Size | Today | Durability needed |
|---|---|---|---|
| Design SOURCE (the workspace) | 0.7–17 kB per file; the whole 275-file eval corpus is 640 kB | `designs/` on disk, `GET`/`PUT /api/file` | HIGH — this is the user's work |
| UI state (last file, panel layout, gutter level, export target) | < 1 kB | `localStorage` already (`main.js:739, 829, 2784, 3460`) | LOW |
| GLB output | 100 kB – several MB | never persisted; rebuilt per geometry hash | NONE — it is DERIVED |

The GLB never needs a store. It is a pure function of the source, the params
and the profile, and the wasm realizer rebuilds it in the browser. Any storage
design that budgets for GLB bytes is solving a problem the IDE does not have.
That removes the one argument that would force IndexedDB.

### The three candidates

**`localStorage`** — synchronous, string only, ~5 MB per origin, and already the
store for every UI key the IDE keeps. A workspace of source text is two orders
of magnitude inside the quota: 5 MB holds the ENTIRE committed corpus twice
over. The synchronous read matters at start-up, because `bufferSources`
(`main.js:67`) is a synchronous `Map` today — a synchronous store swaps in with
no new async plumbing. The failure mode is a `QuotaExceededError` on write,
which the IDE must catch and surface; a silent autosave failure would lose
work.

**IndexedDB** — asynchronous, quota in the hundreds of MB to GB, stores blobs.
It buys headroom the source workspace does not need and costs an async storage
seam plus schema/version handling. It becomes the right answer the day the IDE
caches build output, ships user-supplied textures, or keeps an undo history of
whole buffers.

**File System Access API** — real files, real directories, and it reproduces
today's `--root designs/` behaviour exactly: `showDirectoryPicker()` gives the
IDE a folder, and Save writes the actual file. It is Chromium-only. Firefox has
not shipped it and Safari exposes only the picker-less origin-private part, so
it cannot be the baseline store for a page meant to be shown to anyone with a
link.

### RECOMMENDATION

**Put the workspace behind one small storage seam and back it with
`localStorage` today.** Reasoning, in order of weight:

1. The data is small text and the derived binary is not stored, so the 5 MB
   quota is not a constraint the corpus can reach.
2. `localStorage` is synchronous, which matches the IDE's existing synchronous
   `bufferSources` map — the port becomes "replace the `fetch` in
   `readFileSource`/`saveFile`", not "make the editor async".
3. The IDE ALREADY depends on `localStorage` for four keys, so this adds no new
   platform dependency and no new failure surface.
4. The seam is what makes the choice reversible. `workspace.js` with
   `list()`, `read(path)`, `write(path, src)`, `remove(path)`, `lastFile()` is
   the whole interface; moving to IndexedDB later changes one file and makes
   those five functions async, which the call sites already tolerate because
   `readFileSource` is already `await`ed (`main.js:155`).

The File System Access API is then an OPT-IN upgrade, not the baseline: an
"open folder" button on Chromium that binds the workspace to a real directory,
so the IDE behaves as it does today against `designs/`. On Firefox and Safari
the fallback is import and export by file: `<input type="file" multiple>` to
load, and an anchor download to save. Both browsers do that reliably, and both
are what the Export section (§3) already needs.

### Autosave, reopen, naming, and site-data loss

- **Autosave.** Write the active buffer to the store on the same debounce that
  drives `recompile`, plus on `visibilitychange` and `beforeunload`. A design
  is small, so a whole-buffer write costs nothing measurable. `Ctrl-S` stops
  meaning "persist" (autosave already did) and starts meaning "export a file".
  That is a behaviour change worth naming to the user with the save button's
  label.
- **Reopen last file.** Already implemented and already correct:
  `LAST_FILE_KEY` in `localStorage` (`main.js:739`). The only change is that
  `loadFileList` reads the store instead of `GET /api/files`, and the
  first-run fallback becomes "open the first showcase example" instead of
  `robot_rover.aitna`.
- **Naming and collisions.** Keep the flat name space the service has today —
  one level of `NAME.aitna`, because `import` resolves siblings in one
  directory and the corpus's only multi-file assets use a `lib/` subdirectory
  that the showcase set avoids. On a name collision, suffix (`gem-2.aitna`)
  rather than overwrite; overwriting a design is the one unrecoverable action
  in a store with no server backup.
- **Examples are copy-on-write.** A showcase example opens READ-ONLY from the
  bundled asset. The first edit forks it into the workspace under its own name.
  The pristine example is then always available, and a visitor cannot destroy
  the showcase for their next visit.
- **Clearing site data deletes everything.** There is no server copy, by
  direction. Three mitigations, all cheap: (a) say so in the UI once, near the
  workspace list, not in a modal; (b) make export prominent (§3), because a
  `.aitna` file on the user's disk is the only durable copy; (c) offer "export
  all" as a set of downloads, or one `.zip` — a STORE-method zip is about 60
  lines of plain JS with a CRC-32, so it needs no dependency.
- **Two tabs are a hazard.** `localStorage` has no transactions, so two tabs
  editing the same design race and last-write-wins. Listen for the `storage`
  event and, when another tab writes the design this tab has open, warn rather
  than silently reload. This is a known limit, not a defect to design around.

## 3 · Export

The IDE has NO export path today. `#target-select` (`ide/index.html:18`) exists
and `TARGET_KEY` persists the choice (`main.js:3460`), but the only consumer is
the preview rebuild — there is no download button for source and none for the
GLB. Both are new UI on top of machinery that already exists.

### The `.aitna` path

The buffer is a string the IDE already holds. `new Blob([source], {type:
"text/plain"})` plus an anchor with `download="NAME.aitna"` works on every
target browser. Where `showSaveFilePicker` exists (Chromium), use it, because it
gives the user the directory and the name and it can overwrite the file the
design came from. That is the whole feature.

### The `.glb` path, with the profile

The profile is already a runtime parameter of the wasm call and it already
reaches it:

- `main.js:2185` posts `{ id, source, path, params, overlays, target: exportTarget }`.
- `realize-worker.js` passes `target || "generic"` as the sixth argument of
  `realize_glb_with_overlays`.
- `realize.rs:138` takes `profile: Option<String>`; `parse_profile`
  (`realize.rs:186`) maps the word to a `Profile` row and REFUSES an unknown
  word loudly with the valid list, per the ratified Q2/Q4 rulings.

So the wiring is correct in source. It is inert only against the stale bundle
(§1). Export is therefore: call `wasmRealize` with the chosen profile, take the
returned bytes, and download them — the same call the preview already makes,
with the result routed to a file instead of the viewport.

**The discrepancy disappears.** Today the server path `/api/glb` has no profile
parameter, so a server-built GLB is always `generic` — `main.js:2093` says so in
a comment. A static build has no server path, so there is exactly one realizer
and one profile parameter. The class of bug where a user picks `unity` and gets
`generic` because the wasm worker happened to fall back cannot occur.

**But the fallback also disappears, and that is a real risk.** The wasm worker
answers `ok: false` on an unresolved import, a top-level compile error, a
30-second timeout, or a panic (`realize-worker.js`), and every one of those is
served today by `/api/glb`. With no server, each becomes a hard failure the UI
must state plainly. The unresolved-import case in particular is no longer a
fallback path: in a static build the overlay map IS the file system, so a
missing sibling is a genuine error and must read as one.

## 4 · The examples showcase

### The pool

Three committed post-freeze pools, all ideal idiomatic aitna: `aitna/eval/programs`
(275 files, 640 kB — but 79 are `*_probe.aitna` feature probes and are
disqualified, they are visually incoherent by design), `aitna/gallery` (9 files,
12 kB, with a `README.md` that already curates them one paragraph each), and
`aitna/assets/lib` (9 files, 24 kB, reusable mechanisms). A fourth pool,
`aitna/eval/showcase` (3 files, 5 kB), exists with its own curating README.

Two facts that shape the choice:

- **Only five assets in the whole corpus use `import`**, and all five pull from
  `aitna/eval/programs/lib/`. `spaceship_patrol` needs three siblings
  transitively. Keeping the showcase single-file keeps the bundle a flat list
  and avoids exercising the overlay resolver on a visitor's first click.
- **No committed thumbnails exist.** `aitna/assets/lib/renders/` and
  `aitna/eval/programs/renders/` are gitignored. A card grid with preview
  images needs a render step in the build, or it ships without images.

### The recommended set — eight assets, 21,129 bytes total

Ordered so a visitor's confidence is built before the hardest file is offered.

| # | Asset | Bytes | Why it earns its place |
|---|---|---|---|
| 1 | `gallery/faceted_gem.aitna` | 774 | 11 lines, one solid, two chained bevels on `∂ (planar … on body)`, and it looks like a gem. The whole pitch — a small program denotes a real form — readable in ten seconds. No build cost. |
| 2 | `gallery/gyro_gimbal.aitna` | 845 | First motion, still 14 lines. Three sweeps of a disc along exact `circle` rails, with a `flow` charge racing each ring. Cheapest possible sweep demonstration. |
| 3 | `eval/programs/hexapod.aitna` | 2,543 | First rig, and the strongest argument for parametric over modelled: one `drive` clock, a coupled hip/knee chain, a per-copy phase offset, and 40 lines that walk. No booleans, no sweeps. |
| 4 | `gallery/spectrum_ring.aitna` | 1,163 | Breaks the machine register: animated per-copy SCALE sends a wave around 18 bars. Also the cleanest example of a sub-shape called with a computed argument. 18 boxes — trivial to build. |
| 5 | `eval/programs/gear_spinner_beacon.aitna` | 9,011 | The headline. Two joints, three channels covering three DIFFERENT kinds of motion (rigid spin, silhouette-changing spin, material-only pulse), periods chosen to seam at 4.8 s, the planar-CSG gear idiom with its reasoning inline, and two live knobs (`tooth_count`, `beam`). Fifth, not first: 124 lines rewards a visitor who already trusts the tool. |
| 6 | `gallery/hazard_bollard.aitna` | 1,074 | The only materials slot, at 17 lines: `surface … on body`, seam-correct `uv:chart` wrap, channel-valued roughness. VERIFY the viewport shades textures before shipping it — under a flat renderer it collapses to base colour and says nothing. |
| 7 | `eval/programs/chalice.aitna` | 3,721 | The only revolve, and deliberately not sci-fi: a closed XZ polyline revolved into a thin-walled bowl, commented profile point by profile point. Proves the language is not genre-locked. |
| 8 | `eval/programs/iris_hatch.aitna` | 2,922 | The closer, and the most satisfying thing in the set to scrub: one `aperture` param from 0 to 1 opens six blades, `animate … pingpong` loops it. |

Deliberate exclusions worth recording: `gallery/riven_monolith.aitna` (890 B) is
the best cross-feature composition in the repo — voronoi fracture, then a sweep
along every edge of the result — and is the first asset to ADD as a ninth once
the in-browser build time is measured; it and `neon_lattice_spire` are the two
most expensive small files. `carousel_lamp` (1,776 B) or `assets/lib/piston_ram.aitna`
(2,236 B) should replace `chalice` if anchor-based mounting (`by: foot`,
`attach … to:(planar … @ center)`) is a feature Alex wants front and centre;
the set above does not cover it. `spaceship_patrol` is the only asset showing
animation surviving an `import` — keep it for an "advanced" tab once the bundle
can carry a `lib/` directory.

### How they are bundled

**Build-time inlining, not fetched assets.** Vite's `import.meta.glob(…, { query:
"?raw", eager: true })` over an `ide/src/examples/` directory turns the whole
set into string constants in the main chunk. Reasoning:

- 21 kB of source is 6 kB gzipped — under 2 % of the 1.5 MB the page already
  ships. Fetching them saves nothing measurable and costs eight round trips or
  a manifest plus lazy loading.
- An inlined example cannot 404, cannot race the first paint, and works from a
  `file://` URL, which matters for the LAN mode and for anyone who downloads
  the build.
- The example set becomes a compile-time constant, so a missing file is a build
  failure rather than a runtime one.

The sources should be COPIED into `ide/src/examples/` by a small sync script,
the way `gen_conformance.py` keeps `rust/aitna-core/tests/corpus/` verbatim —
not symlinked and not imported across the repo root, because the IDE build must
stay self-contained. The script also emits a caption per example; the
`aitna/gallery/README.md` blurbs are directly reusable as caption text for the
four gallery entries.

Page-weight cost: **+21,129 B raw, about +6 kB compressed.** Negligible.

## 5 · The two deployment modes

### Measured page weight

I rebuilt the wasm from current Rust source and ran `npm run build`, then
measured every emitted file. This is the REAL total, not the 3.5 MB figure the
`.gitignore` comment carries — that comment describes the older binary.

| File | raw | gzip | brotli |
|---|---|---|---|
| `assets/aitna_wasm_bg-*.wasm` | 3,956,994 | 1,234,170 | 879,017 |
| `assets/index-*.js` (CodeMirror + three.js + the app) | 1,076,126 | 302,819 | 254,410 |
| `assets/index-*.css` | 13,041 | 3,075 | 2,689 |
| `assets/aitna_wasm-*.js` (bindgen glue) | 6,606 | 2,225 | 1,969 |
| `index.html` | 3,527 | 1,242 | 945 |
| `assets/realize-worker-*.js` | 767 | 495 | 402 |
| **TOTAL today** | **5,057,061** | **1,544,026** | **1,139,432** |

What a static build ADDS: the two spec documents `/api/docs` serves
(`aitna_cheatsheet.md` 135,632 B and `aitna_operational_semantics.md` 137,741 B
raw, 47,408 + 48,094 B brotli) and the example set (21,129 B raw, about 6 kB
compressed). Neither is on the critical path — the docs load when the panel
opens.

**Static total: about 5.35 MB raw, 1.24 MB brotli.** The wasm is 78 % of the
raw bytes and 71 % of the compressed bytes, and it stays 879,017 B brotli —
83.8 % of the profile plan's soft 1 MiB budget. Note that `wasm-opt` was SKIPPED
in this build: the local binaryen is v108 and `build-wasm.sh` refuses anything
below 116, because older versions drop the growable externref table and the
module then dies at init. A machine with binaryen ≥ 116 will produce a smaller
binary than the number above.

**The wasm is not on the first-paint path.** `loadWasmRealizer` runs from
`requestIdleCallback` after first paint (`main.js:3451`), and the worker fetches
the binary lazily on its FIRST message, not at construction
(`realize-worker.js`). So the editor is interactive after ~260 kB brotli of JS
and CSS; the 879 kB arrives before the first build. That ordering survives the
static port unchanged and should be protected by a test, because it is the
difference between a page that feels instant and one that does not.

### Cross-origin isolation: NOT required

Established from the build, not assumed:

- `rust/aitna-core/Cargo.toml` sets `manifold-rust = { …, default-features =
  false }` and the comment states the reason in these words: "The `parallel`
  feature (rayon) stays OFF: single-threaded is the ratified build shape,
  because a shared-memory wasm bundle needs COOP+COEP hosting."
- `build-wasm.sh` runs plain `cargo build --target wasm32-unknown-unknown
  --profile wasm-release` (since 2026-10-24; it was `--release`) with no `atomics`/`bulk-memory` threading flags and no
  `RUSTFLAGS`, and `wasm-bindgen --target web`, not `--target web` plus a
  thread shim.
- The bindgen glue EXPORTS `memory` (`InitOutput.memory`, and the JS reads
  `n.memory.buffer`); it does not import a shared memory. A non-shared exported
  memory cannot be a `SharedArrayBuffer`.
- Neither the app chunk nor the glue mentions `SharedArrayBuffer`, and the only
  JS imports the module declares are `Error` and the bindgen throw shim.

**Consequence: no COOP/COEP headers are needed, so every static host works** —
GitHub Pages, Netlify, Cloudflare Pages, S3 plus CloudFront, a plain nginx.
This is the constraint that would have narrowed the host list, and it does not
apply. It should be RE-CHECKED if the `parallel` feature is ever turned on;
that single flag would change the hosting requirement.

### Mode 1 — host on the LAN, to test it now

Once the page is static, "host on the LAN" is: serve `ide/dist` over HTTP on
`0.0.0.0` and open it from another machine. Three ways, in order of preference:

1. `python3 -m http.server --directory ide/dist --bind 0.0.0.0 8080`. Python
   3.12's `mimetypes` already maps `.wasm` to `application/wasm` (verified), so
   `WebAssembly.instantiateStreaming` takes the fast path and does not fall
   back with a console warning.
2. `npm run preview -- --host`, which is vite's own static server.
3. The current service with `--ui ide/dist`, which already binds `0.0.0.0` by
   default (`service.py:872`) and already sends `application/wasm`
   (`service.py:852`). This keeps working and is the migration bridge: the same
   `dist/` serves statically and behind the service, so a not-yet-ported
   endpoint can still be reached while the port proceeds.

Point 3 is why the LAN milestone can come very early. The page does not need
every endpoint gone to be worth testing; it needs the endpoints it still calls
to be reachable.

One caveat that decides between them: a static page opened over plain HTTP from
another machine is NOT a secure context. `localStorage` works, but
`showSaveFilePicker`/`showDirectoryPicker` require a secure context, so the File
System Access upgrade will not appear on a LAN test over `http://192.168.x.x`.
Use `localhost` when testing that path, or serve the LAN over HTTPS.

### Mode 2 — serve statically online

- **No headers required** beyond correct MIME types (see above). Every asset is
  content-hashed by vite, so cache `assets/*` with
  `Cache-Control: public, max-age=31536000, immutable` and `index.html` with
  `no-cache`. That gives a returning visitor a zero-byte page load except for
  the HTML.
- **Compression must be on.** Brotli takes the wasm from 3.96 MB to 879 kB.
  Every host in the list above serves brotli by default; a hand-rolled nginx
  needs `brotli_static` with a pre-compressed `.br` beside the file, because
  on-the-fly brotli at quality 11 for a 4 MB binary per request is not viable.
- **Sub-directory deploys need `base`.** Vite's default `base: "/"` produces
  absolute asset URLs, and the bindgen glue hard-codes
  `new URL("/assets/aitna_wasm_bg-*.wasm", import.meta.url)`. A deploy under
  `example.com/aitna/` needs `base` set at build time.
- **The build is two steps, in order.** `sh rust/aitna-wasm/build-wasm.sh`
  (needs the `wasm32-unknown-unknown` target and a `wasm-bindgen` CLI matching
  the `Cargo.lock` version) THEN `cd ide && npm ci && npm run build`. The wasm
  output is gitignored, so a CI job that only runs `npm run build` fails or,
  worse, builds against whatever stale artifact is cached. That is exactly the
  failure this survey found locally (§1).

### The scratch-file class of problem

`/api/glb` writes `.ide_scratch_{jid}.aitna` into the workspace directory
(`service.py:408`, deleted in a `finally` at `:427`), and `run_synth` does the
same (`:370`). On a fresh checkout `designs/` does not exist, so the first build
failed with a bare `FileNotFoundError`; the fix is the
`os.makedirs(CFG["root"], exist_ok=True)` at `service.py:884`, which is already
in the tree and is not this plan's to touch.

**The static path removes the entire class.** The wasm realizer has no file
system: source reaches it as a string and imports resolve from the overlay map
against a virtual `/ws` root (`realize.rs:157`). There is no scratch file, no
workspace directory, no per-request temporary path, and therefore no state on
disk that a first run can fail to find. Every remaining instance of the pattern
lives behind `/api/glb` and `/api/synthesize`, so it disappears with the server
dependency rather than needing a separate fix.

## 6 · Share by URL

A static page cannot store a shared design, so the LINK must carry it. This is
how Compiler Explorer, the TypeScript playground, Excalidraw and the Mermaid
live editor all share, and before user accounts exist it is the only mechanism
available.

### 6.1 Fragment, not query

The payload goes after `#`. A fragment is never sent to the server, so a static
host, any CDN in front of it, and every access log along the way never see a
user's source. A `?` parameter would break Alex's constraint that nothing
user-authored reaches the server — not deliberately, but in an access log on a
host we do not control. The fragment also escapes every server-side URL length
limit, because no server-side component ever parses it.

Two things to confirm before shipping: the IDE has no router today (it is one
page, `ide/index.html`, and nothing in `main.js` reads `location.hash`), so
there is no router to fight; and any host-level redirect must preserve the
fragment. Browsers preserve the fragment across a 301/302 that does not itself
carry one, but a redirect that ADDS a fragment replaces it, and some hosts'
"add trailing slash" rules are implemented that way. Test the deployed redirect,
do not assume it.

### 6.2 Payload and compression — measured

`CompressionStream('deflate-raw')` then base64url. Measured with the exact
equivalent (`zlib.deflateRawSync` at level 9, then base64url with the padding
stripped), over the showcase set plus the largest asset in the corpus:

| Asset | raw B | deflate B | base64url CHARS |
|---|---|---|---|
| `gallery/faceted_gem.aitna` (smallest showcase) | 774 | 434 | **579** |
| `gallery/gyro_gimbal.aitna` | 845 | 439 | 586 |
| `gallery/hazard_bollard.aitna` | 1,074 | 555 | 740 |
| `gallery/spectrum_ring.aitna` | 1,163 | 643 | 858 |
| `eval/programs/hexapod.aitna` (typical) | 2,543 | 986 | **1,315** |
| `eval/programs/chalice.aitna` | 3,721 | 1,220 | 1,627 |
| `eval/programs/iris_hatch.aitna` | 2,922 | 1,390 | 1,854 |
| `eval/programs/console.aitna` | 7,377 | 2,301 | 3,068 |
| `eval/programs/gear_spinner_beacon.aitna` (largest showcase) | 9,011 | 3,081 | **4,108** |
| `eval/programs/harbor_crane.aitna` (LARGEST in the whole corpus) | 16,782 | 4,404 | **5,872** |

Aitna source compresses to about 30 % of its bytes, and base64url adds a third
back, so the encoded link is roughly 0.35 characters per source byte. **Every
asset in the committed corpus fits in under 6,000 characters**, including the
largest one anybody has authored. This is not a marginal fit — it is an order
of magnitude of headroom against the real limits in §6.3.

`CompressionStream` needs Safari 16.4 (March 2023) or later. On an older
browser the fallback is to emit the payload UNCOMPRESSED — base64url of the raw
UTF-8 — which for the largest corpus asset is 22,376 characters. That still
loads, but it is past the cap recommended below, so the honest fallback is:
compress where available, and where it is not, refuse to CREATE a link above the
cap and offer file export instead. READING a link never needs the fallback to
be good, because `DecompressionStream` ships in the same browsers that ship
`CompressionStream`, and an older browser simply cannot open a compressed link
— it must say so. **Do not add a dependency.** A JS deflate implementation is
~10 kB to serve a browser cohort that is now small, against a page that already
has a file-export path.

### 6.3 The real length limits, and the cap

The "2000 characters" figure in circulation is an old IIS/`URL_MAXLEN` limit and
has nothing to do with a fragment. What actually binds:

- **Browsers.** All current engines accept URLs far past 10,000 characters;
  the address bar, not the parser, is the first thing to give up. No corpus
  asset comes close.
- **Chat clients and unfurlers.** This is the binding constraint, and it is
  softer and less predictable. Slack, Discord and similar preserve the whole
  URL in the message body but truncate the DISPLAYED text; plain-text media
  (email clients that auto-linkify, SMS, some IRC bridges) can break a very
  long URL at a wrap point, which produces a link that looks fine and loads a
  truncated payload. base64url helps here: its alphabet is `A-Za-z0-9-_`, all
  URL-safe with no character an auto-linkifier stops at.
- **The failure mode is the real argument for a cap.** A link that is refused
  is a minor annoyance. A link that is silently truncated by a chat client and
  then fails to decode — or worse, decodes to a partial program — is a bug the
  user blames on us and cannot diagnose.

**RECOMMENDED CAP: 8,000 characters of encoded payload.** It clears the largest
corpus asset (5,872) by 36 %, and it sits inside what every browser and every
mainstream chat client handles without truncation.

Above the cap the IDE must say so plainly — "this design is too large to share
as a link; export the `.aitna` file instead" — with the export button right
there. It must NEVER produce a link that loses the tail. The check is on the
ENCODED length, after compression, so the user's experience matches what
actually goes in the message.

### 6.4 What "view settings" covers

Split by one test: does this setting help the RECIPIENT see what the sender
meant, or is it an artifact of the sender's session?

| Setting | In the link? | Why |
|---|---|---|
| Camera pose (position, target) | **YES** | Pinning the camera on a detail is the whole point of sharing a model. Six floats, quantized. |
| Target consumer profile | **YES** | It changes what an export produces, so a link that says "this is the Unity lowering" must carry it. Small — one word. |
| Geometry param values (`paramVals`) | **YES** | A param binding changes the FORM. A link showing `tooth_count: 20` and arriving at 16 shows a different model from the one the sender described. |
| Animation: paused or playing, and the phase | **YES, as one flag plus one number** | "Look at it here" is a legitimate share. Default to playing; carry a paused phase only when the sender paused. |
| Selected part | **NO** | It drives a properties panel and an amber bbox — sender-session state, and it makes the recipient's first action "dismiss this selection". |
| Joint DOF overrides (`dofOverrides`) | **QUALIFIED** | A deliberately posed rig is worth sharing; a half-scrubbed DOF is noise. Carry them only when the sender has an explicit pose (any override set), and label the button "share this view" so the sender knows the pose travels. |
| Panel layout, gutter diagnostic level, side-tab state | **NO** | Personal to the reader and already persisted per-browser in `localStorage`. A link must not rearrange someone's editor. |

### 6.5 Versioning the payload

Prefix the fragment with a version token, before the base64url payload:
`#a1.<payload>`. Reasoning: a bare leading byte inside the compressed blob
cannot be read without first decompressing, and a payload whose format changed
may not decompress at all. The prefix must be readable BEFORE any decoding.

On an unknown version the reader REFUSES with a clear message — "this link was
made by a newer version of the Aitna IDE; reload the page to update" — and
opens the default first-visit state. It must never attempt a parse it does not
understand, because a mangled parse produces a program the sender never wrote,
attributed to the sender.

The v1 payload should be a compressed JSON object, not a positional blob:
`{v, src, view: {...}}`. JSON compresses well at this size (the measurements
above are of raw source; the view object adds tens of bytes after deflate), and
an unknown FIELD can then be ignored forward-compatibly while an unknown
VERSION is refused. That gives one cheap additive path and one loud breaking
path.

### 6.6 Untrusted source from a stranger

A shared link is source from someone the visitor may not know, realized in the
visitor's browser. There is no `eval` and the realizer is a pure function of
text, so this is not code execution. The risk is resource exhaustion: a
pathological program that hangs or allocates without bound.

What already bounds it: `WASM_WORKER_TIMEOUT_MS = 30000` (`main.js:38`), and
the comment states the intent — "a build that hangs past this budget is treated
as dead: the worker is torn down and respawned". `respawnWasmWorker` terminates
the worker and resolves every pending request. That budget was sized for the
SLOWEST HONEST asset ("30s comfortably covers the corpus's slowest sweep/boolean
assets with headroom"), which is the right number for a user's own work and the
wrong number for a stranger's.

Three gaps to close for the hostile case:

1. **A tighter budget for a shared link than for a local buffer.** A few
   seconds on first load, raised to the normal 30 s once the visitor edits the
   buffer themselves. A visitor who waits 30 s on a blank page leaves.
2. **Memory, which the timeout does not bound.** `Worker.terminate()` frees the
   worker's wasm memory, so the timeout does eventually reclaim an allocation
   runaway — but a wasm `memory.grow` failure inside the 30 s window aborts the
   module, and today that surfaces as a `catch` in the worker answering
   `ok: false` with a console warning. With no server fallback that must become
   a visible message, not a silent no-build.
3. **The fallback that no longer exists.** Every one of these paths currently
   ends in "retry over `/api/glb`". Each needs a real UI state in the static
   build.

None of this needs sandboxing beyond what a Web Worker already gives. It needs
the failure states to be named.

### 6.7 Interaction with the workspace and the showcase

An opened share link must never overwrite the visitor's own work. Load
semantics, in order:

1. A link opens a **transient buffer** named after the design if the payload
   carries a name, else `shared.aitna`. It is NOT in the workspace and NOT
   autosaved.
2. The header states what it is — "shared design (not saved)" — beside a
   **"save a copy"** action.
3. The first EDIT does not silently save either. It marks the buffer dirty and
   leaves the save action prominent. Saving forks it into the workspace under
   the flat naming rule from §2, suffixing on collision.
4. `LAST_FILE_KEY` is NOT updated by opening a link. A visitor who arrives via
   a link, then returns to the bare URL later, must land back on their own last
   design, not the stranger's.

This is the same copy-on-write rule the showcase examples use (§2), which is
the point: a bundled example and a shared link are both READ-ONLY sources that
become the visitor's work only when the visitor asks.

## 7 · Work breakdown

Ordered so the LAN-testable milestone arrives as early as it can. Parts 1–5 are
the milestone: after Part 5 the page compiles, realizes, poses and renders with
NO server call on the interactive path, and can be served from
`python3 -m http.server`. Everything after that restores affordances.

| Part | What it changes | How it is tested | Risk | Mechanical or needs a ruling |
|---|---|---|---|---|
| **1. Rebuild discipline for the wasm bundle** — SHIPPED | Document and enforce "`build-wasm.sh` then `npm run build`". Add a version assertion: the IDE reads `version()` and the argument count of the realize export at start-up and warns loudly on a mismatch. | `node ide/test/wasm-smoke.mjs` after a rebuild; a new assertion that `realize_glb_with_overlays.length === 6`. | LOW | Mechanical. But it fixes a LIVE bug: the target selector is inert against the current local bundle. |
| **2. The workspace storage seam** — SHIPPED | New `ide/src/workspace.js` (`list`/`read`/`write`/`remove`/`lastFile`), backed by `localStorage`. `loadFileList`, `openFile`, `readFileSource`, `saveFile` (`main.js:727-775`) stop calling `/api/files` and `/api/file`. Autosave on the recompile debounce. | A node unit test of the seam against a `localStorage` stub; the playwright smoke (`ide/test/interactive-smoke.mjs`) extended to edit, reload and assert the buffer survives. | LOW | Mechanical, once §2's recommendation is ratified. |
| **3. Examples bundled + first-visit state** — SHIPPED | `ide/src/examples/` populated by a sync script from the corpus; `import.meta.glob` inlining; the file list shows examples read-only; first visit opens example 1 instead of `robot_rover.aitna`. | Sync script re-run is a no-op (byte-compare, the `gen_conformance.py` pattern); smoke asserts every bundled example compiles clean under wasm `check`. | LOW | Needs a ruling on the SET (§4 recommends eight). |
| **4. Client-side check** — SHIPPED | `recompile` (`main.js:872`) calls the wasm `check_module` instead of `POST /api/check`. | The envelope is documented as byte-identical (`lib.rs:86`); add a differential test over the corpus comparing the wasm envelope with `aitna/checker.py`'s. | LOW — the export exists and is gated. | Mechanical. Decide what to do about the missing `rigs` field. |
| **5. Client-side IR + tracks** — SHIPPED | Two new wasm exports: `ir_wire(src, path, params, overlays)` wrapping `compile_static_in_with_resolver` + `to_wire`, and `channel_tracks(...)` reshaping `anim::bake` into the IDE's envelope. `geo_hash` and `_structured_drops` ported to JS. `main.js:883` and `:915` switch over. | `ir_equiv` already gates the wire (388/388) and `anim_equiv` the bake (579/579); add a wasm-level test that the new exports reproduce the service's JSON byte for byte on the showcase set. **`geo_hash` needs its own test** — it must reproduce Python's `json.dumps(sort_keys=True)` canonicalization or the mesh cache silently misses. | MEDIUM — the tracks RESHAPE is new code, not a wrapper. | Mechanical in the core, but the tracks envelope shape needs a decision: reshape in Rust, or export `AnimBake` and reshape in JS. |
| **— LAN MILESTONE — REACHED 2026-08-08** | After Part 5 nothing on the interactive path calls the server. Serve `ide/dist` statically and test on the LAN. | The playwright smoke runs against `python3 -m http.server` with no service at all. | | |
| **6. Export: `.aitna` and `.glb`** — SHIPPED | `#export-glb-btn` calls the SAME browser realizer the preview uses at `exportTarget`, and downloads the bytes; refuses plainly on a running build, a checker error, or no compiled model. Both formats name the file from `displayName(curPath)`. The stated profile comes from the realizer's own `review.target.profile` (`core-worker.js` now passes it through — it used to strip it), not the dropdown. `showSaveFilePicker` NOT done — both exports are plain anchor downloads on every browser; the Chromium upgrade is future work, not a blocker. | `ide/test/static-smoke.mjs`: `exportGlbBytesTest()` asserts `review.target.profile` matches two different selections; a real `page.waitForEvent("download")` asserts the `.aitna` filename; an invalid model asserts the plain refusal. | LOW | Mechanical, as scoped. |
| **7. Share by URL** — SHIPPED | `ide/src/share.js` (new): `encodeShare`/`decodeShare`, deflate-raw + base64url, the `a1.` prefix read before decoding, the 8,000-char cap refusing rather than truncating. `view` carries camera/profile/params/anim always; `dofOverrides` travels only behind the share modal's "share this pose" checkbox (ANSWERS Q6 — that checkbox IS the one place a ruling can change). A link opens a `shared:`-prefixed transient buffer, copy-on-write like an example but NOT auto-forked on first edit (§6.7 point 3) — only on an explicit "save a copy". First build of a shared design gets a tighter timeout (`SHARE_BUILD_TIMEOUT_MS` = 6 s, ANSWERS Q9 as a judgement call) until the visitor's first real text edit. | `ide/test/share-roundtrip.mjs` (new, pure node): round-trip + measured character counts against §6.2's figures, over the cap, over the plan's own four reference assets. `ide/test/static-smoke.mjs`: a FRESH page (same browser context, separate tab) opens a computed link and gets byte-identical source, the banner shows, and the workspace is untouched until save. | LOW-MEDIUM | Both rulings (Q6, Q9) made as documented judgement calls — see `DECISIONS.md`. |
| **8. Docs panel from bundled assets** — SHIPPED | `ide/tools/sync-docs.mjs` (new) copies the two whitelisted spec docs into `ide/src/docs/`, mirroring `sync-examples.mjs`'s discipline; `ide/src/docs/index.js` lazy-loads each as its own chunk (`import.meta.glob`, NOT eager) so the ~273 kB never sits on the first-paint path. `loadDoc` in `main.js` no longer touches `serviceUp` or `/api/docs`. | `ide/test/static-smoke.mjs`: both the cheat sheet and docs tabs render >500 characters of real content with NO service running (the old assertion checked for the "no service" NOTICE — now the panel just works). | LOW | Mechanical. |
| **9. Outline in Rust** — **SHIPPED 2026-08-08** | `rust/aitna-core/src/outline.rs` + the `outline(src)` wasm export. `ast.rs` did NOT need to change; the parse tree already carries spans (`DECISIONS.md`). The one parser change is a span marker on the synthesized `spin` animation. | `ide_envelope_equiv` grew an `outline` arm and `ide_envelope_ref.py` an `outline` envelope: byte-for-byte agreement on all 306 parsing corpus assets, plus the refusal arm on the 9 reject fixtures. | MEDIUM — parse-only, but a new module. | Done. The IDE call site is NOT wired — that is a follow-up slice in `ide/`. |
| **10. Probe in Rust** — **SHIPPED 2026-08-09** | `probe_literal` + export restore hover dimension lines without a service. | Differential test against `aitna/rewrite.py:610` covers every parsed numeric literal in the corpus; the wasm smoke covers the generated export and parse refusal. | MEDIUM | Done. |
| **11. The rewrite engine in Rust** — **SHIPPED 2026-08-10** | `aitna_core::rewrite` has one span-splice engine and 18 route heads, with a `rewrite(src, op, body)` WASM export. Direct modelling works on a static page. | `rewrite_equiv` compares every route's refusal path over the corpus and one positive case per route against `aitna/rewrite.py`; wasm/static/interactive smoke cover the boundary. | **HIGH** — source mutation. | Done. |
| **12. `edit.py` in Rust** — **SHIPPED 2026-08-10** | Five checker-gated operations: `add_finish`, `replace`, `name_operand`, `name_surface`, and `delete`. The compile worker calls the WASM export directly. | `edit_equiv` matches complete Python success envelopes and paired refusals; generated-bundle and static smokes cover the boundary. | MEDIUM-HIGH | Done. |
| **13. `synthesize` in Rust** — **SHIPPED** | `aitna_core::synthesize` resolves the nearest realized triangle, forward-tests provenance, planar, curved, side, and normal-family candidates, and returns preview triangles through a WASM export and worker route. It removes the Blender dependency. | Core tests cover the Python tier cases, polygon cardinality, named provenance, and the positional unnamed naming path; generated-WASM and static IDE smokes cover the boundary. | **HIGH**, reduced by forward-testing every emitted candidate. | Python positional identity is matched at the source boundary: an unnamed hit returns its one innermost geometry-expression span. Rust's structural IR provenance remains internal and does not cross the naming-path contract. |

| **14. AF-14 selected-instance inspector** — **SHIPPED 2026-08-13** | New `instance_records` wasm export (`rust/aitna-wasm/src/lib.rs`) and `core-worker.js` op, called lazily on part selection (never the keystroke compile loop) and cached per document version. `main.js`'s part control panel gains an "instance" section: the provider chain innermost-first (provider head, ordinal, count), the bound closure binders, the generated frame and applied placement, and the sub-shape call's argument bindings, matched to the selected part id by the PATH LAW (innermost path-prefix match, walking `parent_path`). A part not under a distribution shows nothing extra. | `ide/test/instance-records-smoke.mjs` (new): the export returns records for the solar concentrator's nested `map`/`place(ring …)`, a generated `…::<row>__<sector>__pedestal` id resolves to its owning record chain innermost-first, and the fixed `ground` part matches no record. | LOW | Mechanical — the Rust core and its differential gate (`instance_records_equiv.rs`) already shipped as AF-14/TODO item 4a; this Part is the IDE reader. AF-14 stays open only for derived DOF provenance (AF-15/AF-17). |

Parts 9–13 can be dropped, deferred, or reordered without affecting Parts 1–8.
Parts 1–5 must land in order; Parts 6, 7 and 8 are independent of each other.

### Interim state, which matters

Between Part 5 and Part 11 the page is static for the compile loop and still
needs the service for direct modelling. That is not a broken state — it is the
existing deployment (`--ui ide/dist`) with fewer round trips. The rule that
keeps it honest: **every server call must be feature-detected, not assumed.**
When no service answers, the affordance disables itself visibly and the compile
loop carries on. That single discipline is what lets the online showcase ship
before Parts 9–13 exist.

## 8 · Cache invalidation and the update notice (filed 2026-08-15, Alex: build it)

**The structural fact.** The Vite build content-hashes every asset (wasm,
workers, docs, examples), so those are immutable and self-invalidating.
The whole invalidation story therefore collapses onto `index.html`, the
one unhashed entry, and onto the HTTP cache headers the static host
serves for it. A load-time guard already exists: `WASM_EXPECT` in
`main.js` refuses a wasm module whose version or arity mismatches the JS
that loaded it, so a half-cached pairing degrades to a clean refusal.

**The design (three pieces, all serverless):**

1. **Host headers, documented as a deploy requirement**: `index.html`
   ships `no-cache` (etag revalidation). One header on the static host;
   recorded in `ide/README.md` so the eventual deploy cannot miss it.
2. **`version.json` + focus check**: the build writes an unhashed
   `version.json` (build id = the git commit, plus the wasm version).
   On `window` focus the IDE fetches it with `cache: "no-store"`,
   compares against its own baked-in build id, and shows a dismissible
   "a new version is available — reload" toast on mismatch. No
   auto-reload: designs autosave to browser storage, but a forced
   reload mid-edit is hostile. No polling loop; focus is the signal.
3. **No service worker.** Offline use belongs to an installed application
   (a separate project), with a real updater. A SW would add the stale-SW class
   of defects to solve a problem the hash-plus-header scheme already
   solves. A SW does NOT reduce server traffic either: immutable-hashed
   assets already produce zero repeat requests from the HTTP cache.
   **Reopening trigger (2026-08-15):** reports that the browser EVICTS
   the large wasm from the HTTP cache and re-downloads it between
   visits — SW Cache Storage plus `navigator.storage.persist()` is the
   fix for that, and only that.

**The hosting ladder (2026-08-15, Alex; rungs 1–2 REORDERED same day).**
Three rungs, one artifact:

1. **Cloudflare Pages at launch** — free, exact header control
   (`_headers`: true `immutable`, true `no-cache` — §8's design ships
   as specified), brotli (~0.9MB wasm), no bandwidth cap our scale can
   touch. Viable BECAUSE §5 proved no COOP/COEP need.
   *Why not GitHub Pages first, though it also costs zero:* its
   100GB/month bandwidth limit is SOFT with NO metering visible to the
   site owner — no dashboard, no alert; enforcement is an email after
   the fact, or throttling. A launch-day front-page spike
   (~60k cold loads × ~2MB gzip payload) consumes the entire monthly
   cap in one day, blind. The worst failure mode lands on the one
   afternoon that matters most.
2. **GitHub Pages as mirror/fallback** — same artifact, acceptable
   caveats (fixed `max-age=600` headers → "fresh within 10 minutes";
   gzip ~1.3MB wasm) at ordinary traffic, not at spike traffic.
3. **A node host running a full SvelteKit shell** — the rung for user
   accounts, cloud save, and hosted services (the connector relay and
   the analysis-service tiers). The SvelteKit app serves the SAME
   static IDE bundle under a route and adds API routes beside it. The
   migration seam already exists: the IDE bundle stays
   server-agnostic, and `detectService` / `applyLintTierAvailability`
   already degrade gracefully by probing what answers — a hosted
   deployment simply makes more services answer. Keep that property:
   the IDE must never REQUIRE the shell.
(build id = git HEAD; wasm version read from `aitna-wasm/Cargo.toml`,
the source of truth behind `WASM_EXPECT`), `versionJsonPlugin` in
`vite.config.js` (unhashed `dist/version.json`, `__AITNA_BUILD_ID__`
baked via `define`), `ide/src/version-check.js` (pure throttle /
stale-compare / dismiss-until-newer rules, 12 unit tests), the
`#update-banner` ribbon beside `#shared-banner` in both layouts, and
the deploy-requirements header section in `ide/README.md`.

## LIVE OPEN QUESTIONS

These are the decisions this plan cannot make for itself.

- **Q1 — Rust or JavaScript for the span-driven endpoints? RATIFIED: RUST
  (Alex, 2026-08-08).** §1's reasoning holds — the repo's test discipline is
  Python↔Rust differential, and a JS span splice into a user's buffer has
  nothing to be graded against. Alex's ruling adds the general rule: this is
  an IDE, and it will keep growing, so the hot paths need high-performance
  execution. JavaScript is for the UI and for what must touch the DOM. Heavy
  computation belongs in Rust, whatever the endpoint. See `DECISIONS.md`,
  "The IDE computes in Rust and paints in JavaScript". Parts 9 to 13 are
  unblocked; they port `outline`, `probe`, the 18 `rewrite_*` routes, `edit`
  and `synthesize` into `aitna-core`, and `ast.rs` must carry spans for them.
- **Q2 — Does the online showcase ship before direct modelling returns?
  RATIFIED: NO (Alex, 2026-08-08). The online launch WAITS for the full
  port.** Parts 9 to 13 land first, so the public page shows the whole tool,
  not a reduced one. Two consequences. Part 8 does NOT need to hide the
  gizmos, the tool rail or the face-paint panel — that work leaves the plan.
  And the LAN milestone at Part 5 is for OUR testing, not a soft launch, so
  it is graded on whether the interactive path leaves the server, not on
  whether it looks finished.
- **Q3 — `localStorage`, as §2 recommends? RATIFIED: YES (2026-08-08)**, behind
  the five-function seam (`ide/src/workspace.js`). The File System Access
  upgrade is STILL OPEN and is not built: it is Chromium-only and needs a
  secure context, which a LAN test over plain HTTP does not have.
- **Q4 — The showcase set. STILL OPEN.** The eight are shipped as PROVISIONAL
  and live in one table (`ide/tools/sync-examples.mjs`), so a ruling is a
  one-file edit. §4 recommends eight specific assets. Two open
  sub-questions: does the set need to cover anchor-based mounting (swap
  `carousel_lamp` for `chalice`), and does `riven_monolith` join once the
  in-browser build time is measured?
- **Q5 — Do bundled examples get thumbnails?** No renders are committed
  (`renders/` is gitignored everywhere), so a card grid needs a render step in
  the build. A text list needs nothing.
- **Q6 — The share-link cap and its view settings. IMPLEMENTED per §6.3/§6.4's
  own recommendation, NOT RATIFIED — still Alex's call.** The 8,000-char cap
  and the camera/profile/params/anim-always, no-selection-no-layout split are
  built as recommended. The joint-DOF choice is a checkbox in the share modal
  ("share this pose", default unchecked) — ONE place, as asked — rather than a
  separate action, because a modal already gates every share.
- **Q7 — The tracks envelope. RATIFIED: RUST (2026-08-08).**
  `anim::channel_tracks` reshapes it, beside the bake it shares its re-entrant
  compile with, and `ide_envelope_equiv.rs` grades it against
  `service.py::channel_tracks` including the `rig_key` digest. See
  `DECISIONS.md`.
- **Q8 — `check`'s missing `rigs` field. RATIFIED: ADD IT (2026-08-08).**
  `sem::RigHandle` grew to the reference's four fields, `RigIface` grew
  `instances`, `_handle_cyclic` is ported, and `sem::check_full` publishes
  `shapes` + `rigs` from one check pass. The IDE does not read either field
  today; the envelope is a published contract and must not differ by
  deployment. See `DECISIONS.md`.
- **Q9 — What is the hostile-input build budget? IMPLEMENTED as a JUDGEMENT
  CALL, NOT a measurement — still Alex's call.** `SHARE_BUILD_TIMEOUT_MS = 6000`
  in `main.js`, applied from the moment a share link opens until the visitor's
  first real text edit (`docChanged` in the editor's update listener, guarded
  so a slider drag does not count — only a text edit means the visitor has
  taken the design as their own, per §6.6). 6 s comfortably covers every
  showcase example's first build; nothing measured the SLOWEST plausible
  hostile input against it, so this is exactly the "reported, not silently
  changed" number the brief asked for.
- **Q10 — Does the Python service stay?** It remains the Blender path, the
  synthesize path and the development server. This plan assumes it stays and
  stops being REQUIRED. If it is to be retired outright, Part 13 becomes
  mandatory rather than optional.
