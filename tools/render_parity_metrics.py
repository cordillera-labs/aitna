"""Render parity, the metric step: grade the PNGs `render_parity.py` wrote.

    python3 -m venv VENV && VENV/bin/pip install numpy pillow flip-evaluator scikit-image
    VENV/bin/python tools/render_parity_metrics.py OUTDIR [--plates PLATEDIR] [--json OUT.json]

This file is NOT stdlib-only and is not part of the `aitna` package: it needs
the venv above (NVIDIA ꟻLIP via `flip-evaluator`, CIEDE2000 and SSIM via
scikit-image). Put the venv outside the repo.

For each `ASSET__VIEW__VARIANT.png` it grades these pairs (reference first):

    total   A      -> B       what a viewer sees between the two realizers
    proj    A      -> Abox    (b) 3-D Generated vs the 2-D box coordinate
    func    Abox   -> Aimg2k  (a) Blender's pattern node vs Aitna's function
    bake    Aimg2k -> Aimg    (c) the GLB bake size vs 2048 px
    gltf    Aimg   -> B       (d) the glTF shading path
    bake2k  B2k    -> B       (c') the GLB at its own size vs at 2048 px

The MASK is the union of the two images' alpha > 0.5 (the film is
transparent), so the background never counts and a silhouette change does.
Both images are composited over the render's backdrop grey first.

The numbers, all over the mask:
    flip     mean ꟻLIP (LDR, 0.7 m / 0.7 m / 67 ppd default observer)
    de_mean  mean CIEDE2000 ΔE00, per pixel
    de_p95   95th percentile ΔE00, per pixel
    ssim     SSIM, per sRGB channel, averaged (Wang 2004, 7x7 window)
    tone     ΔE00 between the MEAN Lab colours of the two masked images:
             a phase-free number (a shifted noise of the same look scores ~0)
    contrast std(L*) of the test over std(L*) of the reference: the texture's
             contrast, also phase-free
"""
import glob
import json
import os
import sys

import numpy as np
from PIL import Image
import flip_evaluator as flip
from skimage.color import rgb2lab, deltaE_ciede2000
from skimage.metrics import structural_similarity

BACKDROP = np.array([0.10, 0.11, 0.13])     # render.py::_world_gradient's floor, linear

PAIRS = [("total", "A", "B"), ("proj", "A", "Abox"), ("func", "Abox", "Aimg2k"),
         ("bake", "Aimg2k", "Aimg"), ("gltf", "Aimg", "B"), ("bake2k", "B2k", "B")]


def _srgb(c):
    return np.where(c <= 0.0031308, 12.92 * c, 1.055 * np.power(c, 1 / 2.4) - 0.055)


def load(path):
    a = np.asarray(Image.open(path).convert("RGBA")).astype(np.float64) / 255.0
    bg = _srgb(BACKDROP)
    rgb = a[..., :3] * a[..., 3:4] + bg * (1 - a[..., 3:4])
    return rgb, a[..., 3]


def grade(ref_p, test_p):
    r, ra = load(ref_p)
    t, ta = load(test_p)
    mask = (ra > 0.5) | (ta > 0.5)
    fmap, _, _ = flip.evaluate(r.astype(np.float32), t.astype(np.float32), "LDR",
                                applyMagma=False)
    fmap = np.asarray(fmap).reshape(r.shape[:2])
    lr, lt = rgb2lab(r), rgb2lab(t)
    de = deltaE_ciede2000(lr, lt)
    _, smap = structural_similarity(r, t, channel_axis=2, data_range=1.0, full=True)
    mr, mt = lr[mask].mean(0), lt[mask].mean(0)
    sr, st = lr[mask][:, 0].std(), lt[mask][:, 0].std()
    return {"flip": float(fmap[mask].mean()), "de_mean": float(de[mask].mean()),
            "de_p95": float(np.percentile(de[mask], 95)),
            "ssim": float(smap[mask].mean()),
            "tone": float(deltaE_ciede2000(mr[None], mt[None])[0]),
            "contrast": float(st / sr) if sr > 1e-9 else float("nan"),
            "px": int(mask.sum())}, (r, t, fmap, mask)


def heat(fmap, mask):
    """A black -> red -> yellow -> white ramp of ꟻLIP, background dimmed."""
    v = np.clip(fmap, 0, 1)
    rgb = np.stack([np.clip(3 * v, 0, 1), np.clip(3 * v - 1, 0, 1), np.clip(3 * v - 2, 0, 1)], -1)
    rgb[~mask] *= 0.25
    return rgb


def plate(path, r, t, fmap, mask, labels):
    h, w, _ = r.shape
    img = np.concatenate([r, np.ones((h, 8, 3)), t, np.ones((h, 8, 3)), heat(fmap, mask)], 1)
    Image.fromarray((np.clip(img, 0, 1) * 255).astype(np.uint8)).save(path)


def main():
    out = sys.argv[1]
    args = sys.argv[2:]
    plates = args[args.index("--plates") + 1] if "--plates" in args else None
    jpath = args[args.index("--json") + 1] if "--json" in args else None
    if plates:
        os.makedirs(plates, exist_ok=True)
    files = {}
    for p in glob.glob(os.path.join(out, "*__*__*.png")):
        asset, view, var = os.path.basename(p)[:-4].split("__")
        files.setdefault((asset, view), {})[var] = p
    res = {}
    for (asset, view), vs in sorted(files.items()):
        for name, a, b in PAIRS:
            if a in vs and b in vs:
                m, (r, t, fmap, mask) = grade(vs[a], vs[b])
                res.setdefault(asset, {}).setdefault(view, {})[name] = m
                print(f"{asset:28s} {view:6s} {name:7s} {a:>6s}->{b:<6s} "
                      f"flip {m['flip']:.3f}  dE {m['de_mean']:5.2f} p95 {m['de_p95']:5.2f}  "
                      f"ssim {m['ssim']:.3f}  tone {m['tone']:5.2f}  contrast {m['contrast']:.2f}")
                if plates and name in ("total", "proj", "func", "gltf"):
                    plate(os.path.join(plates, f"{asset}__{view}__{name}.png"),
                          r, t, fmap, mask, (a, b))
    if jpath:
        with open(jpath, "w") as f:
            json.dump(res, f, indent=1)
    print("\n| asset | view | A→B ꟻLIP | A→B ΔE00 mean / p95 | A→B tone ΔE00 | A→B contrast "
          "| (b) proj ꟻLIP | (a) func ꟻLIP | (c) bake ꟻLIP | (d) glTF ꟻLIP |")
    print("|---|---|---|---|---|---|---|---|---|---|")

    def f(d, k, key="flip", fmt="{:.3f}"):
        return fmt.format(d[k][key]) if k in d else "–"
    for asset in sorted(res):
        for view in ("normal", "close"):
            d = res[asset].get(view)
            if not d:
                continue
            t = d.get("total")
            de = f"{t['de_mean']:.2f} / {t['de_p95']:.1f}" if t else "–"
            print(f"| {asset} | {view} | {f(d, 'total')} | {de} | {f(d, 'total', 'tone', '{:.2f}')} "
                  f"| {f(d, 'total', 'contrast', '{:.2f}')} | {f(d, 'proj')} | {f(d, 'func')} "
                  f"| {f(d, 'bake')} | {f(d, 'gltf')} |")


if __name__ == "__main__":
    main()
