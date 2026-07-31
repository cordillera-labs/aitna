# Aitna IDE (v0)

Web editor + live renderer for Aitna assets. Edit `.aitna` source with syntax
highlighting and live diagnostics; the model renders in a three.js viewport
with orbit controls; params, animation channels, and every joint DOF are
interactive controls.

## Run

```bash
# backend (compiler + warm Blender geometry service):
python3 -m aitna.service --port 5177 --ui ide/dist

# open http://127.0.0.1:5177/
#
# UI development with hot reload instead:
cd ide && npm install && npm run dev        # http://127.0.0.1:5199, proxies /api
npm run build                               # → ide/dist (what --ui serves)
npm test                                    # pose-engine conformance vs golden vectors
```

## Workspace (loading & saving designs)

The service reads and writes `.aitna` files under `--root`, which **defaults to
the `designs/` workspace** (`../designs`, alongside this IDE). The file dropdown
lists everything there; edits **Save** (Cmd/Ctrl-S or the Save button) back to
that file, and the IDE reopens the last file you edited on relaunch. `designs/`
is gitignored and starts empty — copy a file out of `aitna/assets/lib` to begin.

`designs/` is your editable scratch space; the shipped library sources live in
`aitna/assets/lib` (committed built-ins). To fork a library chassis, either
copy its `.aitna` into `designs/`, or point the service straight at the library
with `--root aitna/assets/lib`. When a design is ready to ship, copy it into
`aitna/assets/lib` and re-run the GLB export.

(Save writes with `PUT /api/file`; the GET/PUT split is why an edit persists on
disk — not just in the browser buffer.)

## How the loop works

- **Edit** → debounced `/api/check` → lint markers (full checker diagnostics).
- Valid → `/api/ir` → canonical asset IR (aitna/ir.py wire format) rebuilds the
  controls and pose data, plus a **geometry hash**.
- Hash changed → `/api/glb` → the warm Blender worker rebuilds meshes (~0.3 s
  warm for a robot, a few seconds for boolean-heavy tiles). Hash unchanged
  (param defaults, `animate` lines, joint exprs, comments) → **no Blender at
  all** — E-ANIM guarantees animated params never change meshes, so posing is
  entirely client-side.
- **Direct modelling**: the right-edge tool rail switches interaction modes —
  select (Q), move (W), rotate (E), scale (R); H toggles the anchor/mount
  handles, Esc deselects. Clicking geometry selects it (amber bbox + props
  panel + source-span highlight in the editor); dragging the gizmo commits a
  span-exact rewrite of the authored literal (`aitna/rewrite.py`) and the
  model rebuilds. Rotate/scale grey out when the selection can't take them.
- **Learnable-Programming affordances** (worrydream.com/LearnableProgramming):
  hovering a numeric literal in the code probes its role (`/api/probe`: call
  head, arg slot, vector component, owning statement) and draws an in-scene
  dimension line / offset arrow on the affected part — instanced parts light
  up ALL their stamps. Press-and-drag horizontally on any number to scrub it
  (step = the literal's own decimal precision, Shift = 10x finer); the source
  updates live and the model follows through the normal compile loop.
- **Structure tree**: the left pane's bottom bar toggles source and tree views
  independently (either or both, VS-Code style). The tree is the AUTHORED
  structure (`/api/outline`, parse-only): one node per source construct — a
  mirrored assembly is one `mirror ×2` node nesting its sub-shape once, never
  per-stamp copies. Clicking a node selects the first stamp in the scene and
  jumps/highlights the authored statement; scene selection highlights back.
- **Posing** runs in `src/pose.mjs` — the JS port of `aitna/rigmath.py`,
  conformance-tested against `aitna/golden/rigmath_golden.json`
  (`npm test`). Coupled drivers (a param feeding joint DOF expressions)
  interpolate server-sampled tables from `/api/tracks`.
- Geometry is loaded ONCE per hash as a rest GLB; the client re-roots each
  part mesh (vertex data is dof-0 world-baked, rotated back from the
  exporter's Y-up) and drives per-part world matrices every frame.

## Layout

- `src/main.js` — app: editor (CodeMirror 6), viewport (three), controls.
- `src/pose.mjs` — pose engine (rigmath port; keep in lockstep, run `npm test`).
- `src/lang.js` — Aitna CodeMirror language (keep word sets in sync with
  `aitna/vocab.py` / the cheatsheet).
- `test/pose-conformance.mjs` — golden-vector conformance (node, no browser).
- Backend endpoints: see `aitna/service.py` docstring.

## Not yet

Outstanding IDE work (chat agent backend, imported sub-shapes in the tree,
motion-path ghosts, param-hover values, the rotate-commit pivot caveat) is
tracked privately, not in this repo. Deliberate v0 cuts still standing:

- Material-channel animation preview (`flow`/emission pulses) — the game
  drives those procedurally; the IDE shows static materials.
- Incremental compile: every edit recompiles the whole shape today (fast
  enough for current assets); a future backend IR could support compiling
  just the changed sub-tree.
