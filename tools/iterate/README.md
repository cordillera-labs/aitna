# Native Aitna iteration harness

Render real `.aitna` models into a repeatable contact sheet without Blender.

## Setup

Install the released Linux `aitna` CLI or supply `--cli /path/to/aitna`.
The controller uses the Python standard library. The renderer needs **VTK**
and contact sheets need **Pillow**. Headless Linux uses **Xvfb**.

```bash
python3 -m pip install vtk pillow
sudo apt-get install -y xvfb
```

## Edit and preview

```bash
# Single source: real GLB + fixed camera views + contact sheet
python3 tools/iterate/iterate.py aitna/eval/programs/beacon_plinth.aitna --out /tmp/aitna-preview --size 512

# Compare revisions (one row per variant)
python3 tools/iterate/iterate.py /tmp/v1.aitna /tmp/v2.aitna --out /tmp/aitna-preview

# Rebuild automatically after source edits
python3 tools/iterate/iterate.py /tmp/design.aitna --watch

# Force refresh after edits to imported libraries
python3 tools/iterate/iterate.py /tmp/design.aitna --force
```

Outputs include `contact-sheet.png`, `index.json`, and per-model cached assets
in `models/<name>-<pathhash>/`: `model.glb`, `views/*.png`,
`export-review.json`, `manifest.json`, and `cache.json`. Manifests include
geometry counts, source diagnostics, scene bounds and timing.

The views are parallel-projection and share model-relative scale. GLB is Y-up:
`front` is +Z, `right` is +X, `top` is +Y. The VTK preview retains base
colors and uses predictable Phong lighting, not full glTF PBR lighting.

## Performance and reliability

Each GLB is imported **once**, with all requested views rendered in one process.
GLB cache key hashes source bytes, CLI binary and target; render key hashes
GLB, renderer source, dimensions and views. Unchanged reruns skip those steps.
Failures (E-* diagnostics, invalid/empty GLB, empty PNG) abort the run.

Note: caching and `--watch` currently only track explicitly listed source
files, not transitive `.aitna` imports. Use `--force` after editing shared modules.

## Tests

```bash
python3 -m unittest discover -s tools/iterate/tests -v
```

Integration checks run when the Aitna binary, VTK and Pillow are installed.
