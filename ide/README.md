# Aitna IDE (v0)

Web editor + live renderer for Aitna assets. Edit `.aitna` source with syntax
highlighting and live diagnostics; the model renders in a three.js viewport
with orbit controls; params, animation channels, and every joint DOF are
interactive controls.

## Run

```bash
# backend (compiler + warm Blender geometry service):
python3 -m aitna.service --port 8093 --ui ide/dist

# open http://127.0.0.1:8093/
#
# UI development with hot reload instead:
cd ide && npm install && npm run dev        # http://127.0.0.1:5199, proxies /api
npm run build                               # → ide/dist (what --ui serves)
npm test                                    # pose-engine conformance vs golden vectors
```

## How the loop works

- **Edit** → debounced `/api/check` → lint markers (full checker diagnostics).
- Valid → `/api/ir` → canonical asset IR (aitna/ir.py wire format) rebuilds the
  controls and pose data, plus a **geometry hash**.
- Hash changed → `/api/glb` → the warm Blender worker rebuilds meshes (~0.3 s
  warm for a robot, a few seconds for boolean-heavy tiles). Hash unchanged
  (param defaults, `animate` lines, joint exprs, comments) → **no Blender at
  all** — E-ANIM guarantees animated params never change meshes, so posing is
  entirely client-side.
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

## Not yet (deliberate v0 cuts)

- Direct modelling on the viewport that writes back to source (the plan's
  end-goal) — needs code↔scene selection mapping first (IR provenance has the
  data; the editor side is unbuilt).
- Material-channel animation preview (`flow`/emission pulses) — the game
  drives those procedurally; the IDE shows static materials.
- Incremental compile (BACKEND_IR_AND_IDE_PLAN phases 4–5): every edit
  recompiles the whole shape today (fast enough for current assets).
