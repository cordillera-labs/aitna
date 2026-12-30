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

# High-frequency procedural textures in a close-up preview (new native CLI)
python3 tools/iterate/iterate.py /tmp/design.aitna --texture-size 2048 --size 1024
```

Outputs include `contact-sheet.png`, `index.json`, and per-model cached assets
in `models/<name>-<pathhash>/`: `model.glb`, `views/*.png`,
`export-review.json`, `manifest.json`, and `cache.json`. Manifests include
geometry counts, source diagnostics, scene bounds and timing.

The views are parallel-projection and share model-relative scale. GLB is Y-up:
`front` is +Z, `right` is +X, `top` is +Y. Untextured parts use
predictable Phong preview lighting. **Textured parts retain their imported
glTF PBR texture bindings**; switching them to Phong turns baked textures
white. The preview adjusts metallic/roughness for visibility without an
environment cubemap, so it is not photometric PBR reference output.

## Performance and reliability

`--texture-size` limits the procedural material bake resolution in the native
exporter; `--size` sets the PNG camera-view resolution. They are independent,
and the texture setting is part of the export cache key. This option requires
a newer Aitna CLI supporting `--texture-size` (PR #7); existing CLI versions
remain usable when the flag is omitted.

Each GLB is imported **once**, with all requested views rendered in one process.
GLB cache key hashes source bytes, CLI binary and target; render key hashes
GLB, renderer source, dimensions and views. Unchanged reruns skip those steps.
Failures (E-* diagnostics, invalid/empty GLB, empty PNG) abort the run.

The driver resolves directly referenced `texture(image: "file.png")`
rasters relative to their owning .aitna source, executes the native CLI
from that source directory, and includes image bytes in cache keys and
`--watch` file monitoring. Missing directly referenced images fail closed
instead of baking the fallback magenta marker.

Note: caching and `--watch` still do **not** track transitive `.aitna`
imports. Use `--force` after editing shared modules.

## Tests

```bash
python3 -m unittest discover -s tools/iterate/tests -v
```

Integration checks run when the Aitna binary, VTK and Pillow are installed.
