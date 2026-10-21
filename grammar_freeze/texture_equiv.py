#!/usr/bin/env python3
"""
texture_equiv — the PROCEDURAL TEXTURE differential: the Rust rasterizer's baked
image against a reference image this file bakes in pure Python.

    PYTHONPATH=. python3 grammar_freeze/texture_equiv.py --gate
    PYTHONPATH=. python3 grammar_freeze/texture_equiv.py --selftest
    PYTHONPATH=. python3 grammar_freeze/texture_equiv.py --only tex_patterns --verbose
    PYTHONPATH=. python3 grammar_freeze/texture_equiv.py --update-baseline

The gate also grades TEXTURE TREES and IMAGE leaves (texture-sort plan §2.3 to
§2.6): the Rust per-sample tree evaluator (`aitna textures --tree`) against
`sample_tree` below, on a case table (`tree_cases`). Each case compares exact
point samples and a baked raster. The tree cases count in the same PASS total.

WHY THIS IS A SEPARATE INSTRUMENT FROM `material_equiv`
--------------------------------------------------------------------------------
`material_equiv` grades a VECTOR — slot names in `material_index` order, per-slot
area, and the scalar PBR record — against a BLENDER-baked golden, with relative
tolerances. This file grades an IMAGE against a PYTHON-baked reference, with a
perceptual metric. Three things differ, and each one would corrupt the other
instrument if the two shared a baseline:

  * The REFERENCE SOURCE. `material_equiv`'s reference is Blender. Blender is
    NOT the reference here, and that is a measurement, not a preference — see
    the next section.
  * The METRIC CLASS. A relative tolerance on a number answers "how far off";
    SSIM answers "does a viewer see the same pattern". One baseline cannot mean
    both.
  * The FAILURE MODE. A material vector fails by naming, ordering or area. A
    raster fails by grain, phase, tone or aliasing. Reading one file's counts
    would tell a reviewer nothing about the other's.

WHAT "PARITY" MEANS HERE, AND THE MEASUREMENT THAT DECIDED IT
--------------------------------------------------------------------------------
STEP ZERO of this work exported the Blender reference GLB for three textured
corpus assets and read the JSON back (`P-tex-report.md` §1). The finding:

    Blender's glTF exporter DROPS a procedural pattern entirely. For
    `tex_patterns_probe` it wrote seven materials with `metallicFactor` and
    `roughnessFactor` and NO `baseColorFactor` at all — which a viewer reads as
    flat WHITE — no `images`, no `textures`, no `samplers`. For
    `decal_placard` it wrote 2 of the 6 material slots, because five flush
    decals composite onto the SAME polygons and only the last one keeps the
    polygon's material index. For `tex_flow_probe` it wrote a plain emissive
    and no trace at all.

So the reference GLB carries LESS of the author's intent than a baked raster
does. Grading the Rust GLB against it would pin the port to a defect. The
reference this file grades against is therefore the AITNA-INTENDED appearance,
rasterized here in pure Python from the `TextureDef` the IR wire carries.

The pattern contract both implementations meet is written down once, in
`rust/aitna-core/src/texbake.rs`'s module documentation, and implemented twice:
there, and in `_sample` below. The three constants that are not free — the grid
mortar width, the dot thresholds, and the wave's `20 / π` — come from the
reference's own Blender node settings, so a baked pattern reads at the grain the
Blender render shows.

NO GOLDEN FILES, ON PURPOSE
--------------------------------------------------------------------------------
`mesh_equiv` and `material_equiv` commit goldens because their reference needs
Blender, which CI does not have. This reference is 200 lines of stdlib Python
that runs in under a second. A committed image would add a staleness failure
mode and 200 KB a texture, and would buy nothing: the reference is not a
measurement of an external system, it is the specification itself. What IS
committed is the baseline ratchet — the counts — exactly like the other gates.

THE METRIC
--------------------------------------------------------------------------------
SSIM (Wang et al. 2004) over 8×8 non-overlapping windows, computed PER COLOUR
CHANNEL and averaged. Per channel, not on luminance: a luminance-only SSIM
scores a hue swap 1.0, and `colours:` is the field an author most often gets
wrong. The window statistics are the standard ones — for windows x and y,

    SSIM(x, y) = (2 μx μy + C1)(2 σxy + C2) / ((μx² + μy² + C1)(σx² + σy² + C2))

with C1 = (0.01·255)², C2 = (0.03·255)². The score is the mean over windows and
channels. A flat window pair scores 1 by construction, which is right: two
identical flat regions ARE identical.

The threshold is high because the two implementations run the SAME algorithm,
so the only expected difference is the last bit of a transcendental — see
`SSIM_MIN`'s own comment for the measurement that set it.
"""
from __future__ import annotations

import argparse
import base64
import contextlib
import glob
import json
import math
import os
import subprocess
import sys
import time
import zlib

REPO = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
if REPO not in sys.path:
    sys.path.insert(0, REPO)

from grammar_freeze import gate_timing, rust_bin          # noqa: E402

BASELINE_PATH = os.path.join(os.path.dirname(os.path.abspath(__file__)),
                             "texture_equiv_baseline.json")

TARGET_GLOBS = [
    "aitna/eval/programs/**/*.aitna",
    "aitna/assets/lib/**/*.aitna",
    "aitna/gallery/**/*.aitna",
]

# The pass mark. MEASURED, not guessed: both implementations run the same
# pattern algorithm over the same constants, so the only divergence available to
# them is the last bit of `sin`/`pow` (Rust goes through `libm`, Python through
# the platform libm) and the 8-bit quantization that can turn a half-ULP into
# one code value. Over the whole corpus the WORST observed score is recorded in
# `P-tex-report.md`; this number sits below it with room for a one-code-value
# quantization flip on a future platform, and far above anything a real pattern
# defect could reach — a single wrong constant (the wave's `20/π` dropped, say)
# scores under 0.6, and the sabotage selftest pins that.
SSIM_MIN = 0.995

# The second guard. SSIM is a STRUCTURAL metric: it is insensitive to a small
# uniform shift, which is exactly what a wrong `range:` remap or a wrong
# linear-to-sRGB transfer produces. Mean absolute error per channel catches it.
MAE_MAX = 2.0            # 8-bit code values, out of 255

PX = 256                 # must match `texbake::PX`
SS = 2                   # must match `texbake`'s supersampling factor


# ============================================================ the reference ==
# A statement-for-statement twin of `rust/aitna-core/src/texbake.rs`. Keep the
# two in step: a change to one is a change to the contract, and the contract
# lives in that module's documentation.

def _hash2(x: int, y: int) -> int:
    h = ((x & 0xFFFFFFFF) * 374761393) & 0xFFFFFFFF
    h ^= ((y & 0xFFFFFFFF) * 668265263) & 0xFFFFFFFF
    h ^= h >> 13
    h = (h * 1274126177) & 0xFFFFFFFF
    return (h ^ (h >> 16)) & 0xFFFFFFFF


def _rand01(x: int, y: int, salt: int) -> float:
    return _hash2((x + salt * 7919) & 0xFFFFFFFF,
                  (y - salt * 104729) & 0xFFFFFFFF) / 4294967296.0


def _fade(t: float) -> float:
    return t * t * t * (t * (t * 6.0 - 15.0) + 10.0)


def _wrap(c: int, period: int) -> int:
    return c % period if period > 0 else c


def _perlin(x: float, y: float, period: int) -> float:
    xi, yi = math.floor(x), math.floor(y)
    fx, fy = x - xi, y - yi
    ix, iy = int(xi), int(yi)

    def grad(cx: int, cy: int, dx: float, dy: float) -> float:
        a = _rand01(_wrap(cx, period), _wrap(cy, period), 1) * math.tau
        return math.cos(a) * dx + math.sin(a) * dy

    u, v = _fade(fx), _fade(fy)
    n00 = grad(ix, iy, fx, fy)
    n10 = grad(ix + 1, iy, fx - 1.0, fy)
    n01 = grad(ix, iy + 1, fx, fy - 1.0)
    n11 = grad(ix + 1, iy + 1, fx - 1.0, fy - 1.0)
    a = n00 + u * (n10 - n00)
    b = n01 + u * (n11 - n01)
    return a + v * (b - a)


def _fbm(x: float, y: float, period: int) -> float:
    s = 0.0
    amp = 1.0
    norm = 0.0
    f = 1.0
    for octave in range(4):
        s += amp * _perlin(x * f, y * f, period << octave)
        norm += amp
        amp *= 0.5
        f *= 2.0
    return min(1.0, max(0.0, 0.5 + 0.5 * s / norm))


def _voronoi_f1(x: float, y: float, randomness: float, period: int) -> float:
    cx, cy = int(math.floor(x)), int(math.floor(y))
    best = float("inf")
    for dy in (-1, 0, 1):
        for dx in (-1, 0, 1):
            gx, gy = cx + dx, cy + dy
            hx, hy = _wrap(gx, period), _wrap(gy, period)
            px = gx + 0.5 + randomness * (_rand01(hx, hy, 2) - 0.5)
            py = gy + 0.5 + randomness * (_rand01(hx, hy, 3) - 0.5)
            d = (px - x) ** 2 + (py - y) ** 2
            if d < best:
                best = d
    return math.sqrt(best)


def _smoothstep(e0: float, e1: float, x: float) -> float:
    t = min(1.0, max(0.0, (x - e0) / max(e1 - e0, 1e-12)))
    return t * t * (3.0 - 2.0 * t)


def _mix3(a, b, t):
    return [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t]


# kind → (cells per tile, lattice period): `texbake::metric_tile`'s table.
_METRIC_TILE = {"checker": (2.0, 0), "grid": (1.0, 0), "dots": (8.0, 8),
                "voronoi": (8.0, 8), "noise": (8.0, 8),
                "wave": (math.pi * math.pi / 10.0, 0)}


def spec_of(tdef: dict, metric: bool = True) -> dict:
    """A `TextureDef` wire record reduced to what the rasterizer reads —
    `texbake::spec_from_def`. Returns None for an image-backed texture (the
    raster is the file's, not this rasterizer's). `metric=False` is
    `region_spec_from_def`: a `pitch:` leaf is `1 / pitch` repeats over the
    region, with no seamless tile."""
    pitch = tdef.get("pitch")
    if pitch:
        scale = 1.0 / max(float(pitch), 1e-6)
    else:
        scale = max(float(tdef.get("scale") or 1.0), 1e-4)
    colors = [list(map(float, c)) for c in (tdef.get("colours") or []) if c]
    two_tone = len(colors) >= 2
    base, accent = (colors[0], colors[1]) if two_tone else ([0.75, 0.75, 0.75],
                                                            [0.18, 0.18, 0.18])
    rng = tdef.get("range")
    rng = (float(rng[0]), float(rng[1])) if rng and len(rng) >= 2 else None
    if tdef.get("image"):
        # This function never sees a LOADABLE image (the caller filters those
        # out); a broken one is the loud magenta marker.
        return {"kind": "missing_texture", "scale": 8.0, "base": [1.0, 0.0, 1.0],
                "accent": [0.03, 0.03, 0.03], "two_tone": True, "range": rng,
                "period": 0, "tile_m": None}
    pat = tdef.get("pattern") or "checker"
    if pat not in ("checker", "grid", "dots", "voronoi", "wave", "noise"):
        pat = "gradient"       # gradient, and any unrecognised word
    # R14: `range:` remaps the RAW field. With no `colours:` a stated range
    # replaces the five two-tone patterns' default grey ends, and the output
    # remap is not applied again — `texbake::spec_from_def`, same comment.
    if not two_tone and rng is not None and pat in ("checker", "grid", "dots",
                                                     "voronoi", "wave"):
        lo, hi = rng
        base, accent, rng = [lo, lo, lo], [hi, hi, hi], None
    # A `pitch:` leaf bakes a seamless METRIC tile — `texbake::metric_tile`.
    period, tile_m = 0, None
    if pitch and metric and pat in _METRIC_TILE:
        scale, period = _METRIC_TILE[pat]
        tile_m = scale * max(float(pitch), 1e-6)
    return {"kind": pat, "scale": scale, "base": base, "accent": accent,
            "two_tone": two_tone, "range": rng, "period": period, "tile_m": tile_m}


def _sample(spec: dict, x: float, y: float):
    s = spec["scale"]
    base, accent = spec["base"], spec["accent"]
    k = spec["kind"]
    if k in ("checker", "missing_texture"):
        c = base if (math.floor(x * s) % 2) == (math.floor(y * s) % 2) else accent
    elif k == "grid":
        m = 0.04
        fx, fy = (x * s) % 1.0, (y * s) % 1.0
        c = accent if (fx < m or fx > 1 - m or fy < m or fy > 1 - m) else base
    elif k == "dots":
        d = _voronoi_f1(x * s, y * s, 0.35, spec["period"])
        c = _mix3(base, accent, 1.0 - _smoothstep(0.26, 0.34, d))
    elif k == "voronoi":
        d = min(1.0, max(0.0, _voronoi_f1(x * s, y * s, 1.0, spec["period"])))
        c = _mix3(base, accent, d)
    elif k == "wave":
        f = 0.5 + 0.5 * math.sin(x * s * 20.0 / math.pi)
        c = _mix3(base, accent, min(1.0, max(0.0, f)))
    elif k == "noise":
        f = _fbm(x * s, y * s, spec["period"])
        c = _mix3(base, accent, f) if spec["two_tone"] else [f, f, f]
    else:                                                     # gradient
        f = min(1.0, max(0.0, x * s))
        c = _mix3(base, accent, f) if spec["two_tone"] else [f, f, f]
    lohi = spec["range"]
    if lohi is not None:
        lo, hi = lohi
        c = [lo + (hi - lo) * v for v in c]
    return c


def _srgb(c: float) -> int:
    c = min(1.0, max(0.0, c))
    v = 12.92 * c if c <= 0.0031308 else 1.055 * (c ** (1.0 / 2.4)) - 0.055
    return int(v * 255.0 + 0.5)


def _linear8(c: float) -> int:
    return int(min(1.0, max(0.0, c)) * 255.0 + 0.5)


def bake(spec: dict, px: int = PX, color: bool = True) -> bytes:
    """One unit cell of the pattern — `texbake::bake`."""
    out = bytearray()
    n = float(SS * SS)
    enc = _srgb if color else _linear8
    for j in range(px):
        for i in range(px):
            acc = [0.0, 0.0, 0.0]
            for sj in range(SS):
                for si in range(SS):
                    x = (i + (si + 0.5) / SS) / px
                    y = (j + (sj + 0.5) / SS) / px
                    c = _sample(spec, x, y)
                    acc[0] += c[0]
                    acc[1] += c[1]
                    acc[2] += c[2]
            out += bytes(enc(v / n) for v in acc)
    return bytes(out)


def bake_flow(flow: float, width: float, px: int = PX) -> bytes:
    """The travelling trace, frozen at its authored position — `bake_flow`."""
    ambient = 0.15
    hw = max(width / 2.0, 1e-4)
    row = bytearray()
    for i in range(px):
        u = (i + 0.5) / px
        a = (u - flow) % 1.0
        d = min(a, 1.0 - a)
        band = min(1.0, max(0.0, 1.0 - d / hw))
        v = _srgb(ambient + (1.0 - ambient) * band)
        row += bytes((v, v, v))
    return bytes(row) * px


# ==================================================================== SSIM ==

def ssim(a: bytes, b: bytes, w: int, h: int, win: int = 8) -> float:
    """Mean SSIM over `win`×`win` non-overlapping windows, per channel."""
    c1 = (0.01 * 255.0) ** 2
    c2 = (0.03 * 255.0) ** 2
    total = 0.0
    count = 0
    n = float(win * win)
    for by in range(0, h - win + 1, win):
        for bx in range(0, w - win + 1, win):
            for ch in range(3):
                sa = sb = saa = sbb = sab = 0.0
                for y in range(by, by + win):
                    row = (y * w + bx) * 3 + ch
                    for k in range(win):
                        va = a[row + 3 * k]
                        vb = b[row + 3 * k]
                        sa += va
                        sb += vb
                        saa += va * va
                        sbb += vb * vb
                        sab += va * vb
                ma, mb = sa / n, sb / n
                va = saa / n - ma * ma
                vb = sbb / n - mb * mb
                cov = sab / n - ma * mb
                total += (((2 * ma * mb + c1) * (2 * cov + c2))
                          / ((ma * ma + mb * mb + c1) * (va + vb + c2)))
                count += 1
    return total / max(count, 1)


def mae(a: bytes, b: bytes) -> float:
    """Mean absolute error in 8-bit code values."""
    return sum(abs(x - y) for x, y in zip(a, b)) / max(len(a), 1)


# ============================================================== PNG decode ==

def decode_png(data: bytes) -> tuple[int, int, bytes]:
    """(w, h, RGB8 pixels) from an 8-bit RGB PNG. Stdlib `zlib` only — this also
    grades the hand-rolled encoder in `rust/aitna-core/src/png.rs`, because a
    stream it cannot round-trip is a GLB no viewer can read."""
    if data[:8] != b"\x89PNG\r\n\x1a\n":
        raise ValueError("not a PNG")
    off = 8
    idat = bytearray()
    w = h = None
    while off < len(data):
        ln = int.from_bytes(data[off:off + 4], "big")
        kind = data[off + 4:off + 8]
        body = data[off + 8:off + 8 + ln]
        if kind == b"IHDR":
            w = int.from_bytes(body[0:4], "big")
            h = int.from_bytes(body[4:8], "big")
            if body[8] != 8 or body[9] != 2:
                raise ValueError(f"expected 8-bit RGB, got depth {body[8]} type {body[9]}")
        elif kind == b"IDAT":
            idat += body
        off += 12 + ln
    raw = zlib.decompress(bytes(idat))
    stride = w * 3
    px = bytearray()
    for y in range(h):
        f = raw[y * (stride + 1)]
        if f != 0:
            raise ValueError(f"row {y}: filter {f}, this decoder reads type 0 only")
        px += raw[y * (stride + 1) + 1:(y + 1) * (stride + 1)]
    return w, h, bytes(px)


# ====================================================== the texture TREE ==
# The per-sample evaluator of a texture EXPRESSION (texture-sort plan §2.1 to
# §2.6), a statement-for-statement twin of the "texture tree" section of
# `rust/aitna-core/src/texbake.rs`. A channel value is a JSON value:
#
#   * a number `c`                       -> the grey constant (c, c, c)
#   * a 3-array [r, g, b]                -> that constant colour
#   * {"$": "TextureDef", ...}           -> a pattern leaf or an image leaf
#   * {"$": "TexOp", "op": "mix", "args": [a, b, m]}
#   * {"$": "TexOp", "op": "mul" | "add" | "sub", "args": [a, b]}
#   * {"$": "TexOp", "op": "smoothstep" | "clamp" | "remap", "args": [t, lo, hi]}
#
# `mix(a, b, m)(x, y) = a + L(m) * (b - a)`, per component, with `L` the
# luminance. `mul`, `add`, `sub` and `remap` (`lo + (hi - lo) * t`) work per
# component. `smoothstep` and `clamp` read `L(t)` and give a grey; they are the
# only operations that bound a value. Every leaf reads the REGION coordinate and its own
# REGION spec (`spec_of(.., metric=False)`): the metric unit of `pitch:` inside
# a tree is the realizer's job, not this evaluator's. This file reads the JSON
# form of a tree. The in-memory dataclass form (`G.TexOp`) is not read here: the
# reference harvest already goes through `geo_to_json`.

MAX_DIM = 4096             # must match `png::MAX_DIM`
MAX_TREE_DEPTH = 64        # must match `texbake::MAX_TREE_DEPTH`

_JPEG_MSG = "a JPEG image inside a composed texture is not supported yet; use a PNG"


def luminance(c) -> float:
    """`texbake::luminance`: the Rec. 709 luminance of a linear triple."""
    return 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]


def _paeth(a: int, b: int, c: int) -> int:
    p = a + b - c
    pa, pb, pc = abs(p - a), abs(p - b), abs(p - c)
    if pa <= pb and pa <= pc:
        return a
    return b if pb <= pc else c


def decode_png_rgb8(data: bytes) -> tuple[int, int, bytes]:
    """`png::decode_rgb8`: (w, h, RGB8) of a PNG of colour type 0, 2, 3, 4 or 6
    at depth 8 or 16 (the high byte). Stdlib `zlib` and the five scanline
    filters. Alpha is dropped. Raises ValueError on anything else."""
    if data[:8] != b"\x89PNG\r\n\x1a\n":
        raise ValueError("not a PNG file (bad signature)")
    off, ihdr, palette, idat, ended = 8, None, [], bytearray(), False
    while off + 12 <= len(data):
        ln = int.from_bytes(data[off:off + 4], "big")
        kind = data[off + 4:off + 8]
        end = off + 12 + ln
        if end > len(data):
            raise ValueError("a PNG chunk passes the end of the file")
        body = data[off + 8:end - 4]
        if kind in (b"IHDR", b"PLTE", b"IDAT"):
            if zlib.crc32(data[off + 4:end - 4]) != int.from_bytes(data[end - 4:end], "big"):
                raise ValueError(f"the {kind.decode()} chunk fails its CRC check")
        if kind == b"IHDR":
            if ihdr is not None or len(body) != 13:
                raise ValueError("the IHDR chunk is not valid")
            w = int.from_bytes(body[0:4], "big")
            h = int.from_bytes(body[4:8], "big")
            depth, ctype, comp, filt, interlace = body[8:13]
            if w == 0 or h == 0:
                raise ValueError("the image has a zero width or height")
            if w > MAX_DIM or h > MAX_DIM:
                raise ValueError(f"the image is {w}x{h} pixels, over the limit")
            if comp or filt:
                raise ValueError("the PNG compression or filter method is not 0")
            if interlace:
                raise ValueError("an interlaced (Adam7) PNG is not supported")
            ok = {0: (1, 2, 4, 8, 16), 3: (1, 2, 4, 8), 2: (8, 16), 4: (8, 16),
                  6: (8, 16)}.get(ctype)
            if ok is None or depth not in ok:
                raise ValueError("the PNG colour type or bit depth is not valid")
            if depth < 8:
                raise ValueError(f"a PNG of bit depth {depth} is not supported (use 8)")
            ihdr = (w, h, depth, ctype)
        elif kind == b"PLTE":
            palette = [tuple(body[i:i + 3]) for i in range(0, len(body), 3)]
        elif kind == b"IDAT":
            if ihdr is None:
                raise ValueError("an IDAT chunk comes before IHDR")
            idat += body
        elif kind == b"IEND":
            ended = True
            break
        off = end
    if ihdr is None or not ended:
        raise ValueError("the PNG has no IHDR or no IEND chunk")
    w, h, depth, ctype = ihdr
    if ctype == 3 and not palette:
        raise ValueError("a palette PNG has no PLTE chunk")
    channels = {0: 1, 3: 1, 4: 2, 2: 3, 6: 4}[ctype]
    step = depth // 8
    bpp = channels * step
    stride = w * bpp
    want = h * (stride + 1)
    d = zlib.decompressobj()
    raw = d.decompress(bytes(idat), want + 1)
    if len(raw) != want:
        raise ValueError("the image data is not the length its header says")
    out = bytearray()
    prev = bytearray(stride)
    for y in range(h):
        k = raw[y * (stride + 1)]
        row = bytearray(raw[y * (stride + 1) + 1:(y + 1) * (stride + 1)])
        for i in range(stride):
            a = row[i - bpp] if i >= bpp else 0
            b = prev[i]
            c = prev[i - bpp] if i >= bpp else 0
            if k == 1:
                row[i] = (row[i] + a) & 255
            elif k == 2:
                row[i] = (row[i] + b) & 255
            elif k == 3:
                row[i] = (row[i] + (a + b) // 2) & 255
            elif k == 4:
                row[i] = (row[i] + _paeth(a, b, c)) & 255
            elif k != 0:
                raise ValueError(f"a scanline has the unknown filter type {k}")
        for px in range(w):
            s = [row[px * bpp + j * step] for j in range(channels)]
            if ctype in (0, 4):
                out += bytes((s[0], s[0], s[0]))
            elif ctype in (2, 6):
                out += bytes(s[:3])
            else:
                if s[0] >= len(palette):
                    raise ValueError("a palette index is outside the PLTE chunk")
                out += bytes(palette[s[0]])
        prev = row
    return w, h, bytes(out)


class ImageGrid:
    """`texbake::ImageGrid`: the 8-bit samples and the decode table."""

    def __init__(self, png_bytes: bytes, decode: str):
        self.w, self.h, self.rgb = decode_png_rgb8(png_bytes)
        self.lut = []
        for i in range(256):
            c = i / 255.0
            if decode == "linear":
                self.lut.append(c)
            elif c <= 0.04045:
                self.lut.append(c / 12.92)
            else:
                self.lut.append(((c + 0.055) / 1.055) ** 2.4)

    def _texel(self, i: int, j: int):
        i %= self.w
        j %= self.h
        o = (j * self.w + i) * 3
        return [self.lut[self.rgb[o]], self.lut[self.rgb[o + 1]], self.lut[self.rgb[o + 2]]]

    def sample(self, filt: str, x: float, y: float):
        """Column `x * W`, row `y * H`; row 0 is the first row in the file."""
        x = x if math.isfinite(x) else 0.0
        y = y if math.isfinite(y) else 0.0
        u, v = x * self.w, y * self.h
        if filt == "nearest":
            return self._texel(math.floor(u), math.floor(v))
        fu, fv = u - 0.5, v - 0.5              # texel i has its centre at i + 0.5
        u0, v0 = math.floor(fu), math.floor(fv)
        tx, ty = fu - u0, fv - v0

        def row(j):
            return _mix3(self._texel(u0, j), self._texel(u0 + 1, j), tx)
        return _mix3(row(v0), row(v0 + 1), ty)


def _embedded_image(spec: str, base_dir):
    """`texbake::embedded_image`: (bytes, mime) or None."""
    try:
        if spec.startswith("data:"):
            _, b64 = spec[5:].split(",", 1)
            data = base64.b64decode(b64 + "=" * (-len(b64) % 4))
        else:
            path = spec if (os.path.isabs(spec) or base_dir is None) else os.path.join(base_dir, spec)
            with open(path, "rb") as fh:
                data = fh.read()
    except (OSError, ValueError):
        return None
    if data.startswith(b"\x89PNG"):
        return data, "image/png"
    if data.startswith(b"\xff\xd8\xff"):
        return data, "image/jpeg"
    return None


def build_tree(v, base_dir=None, notes=None, cache=None, depth=0):
    """`texbake::node_from_value_noted`. A node is a tuple: ("const", rgb),
    ("leaf", spec), ("image", grid, filter), ("mix", a, b, m), ("mul" | "add" |
    "sub", a, b) or ("smoothstep" | "clamp" | "remap", t, lo, hi). Raises
    ValueError with the text the Rust builder returns."""
    notes = notes if notes is not None else []
    cache = cache if cache is not None else {}
    if depth > MAX_TREE_DEPTH:
        raise ValueError(f"a texture expression is deeper than {MAX_TREE_DEPTH} levels")
    if isinstance(v, bool):
        raise ValueError("a texture expression must be a number, a 3-array or a node")
    if isinstance(v, (int, float)):
        return ("const", [float(v)] * 3)
    if isinstance(v, list):
        if len(v) == 3 and all(isinstance(c, (int, float)) and not isinstance(c, bool) for c in v):
            return ("const", [float(c) for c in v])
        raise ValueError("a texture constant array must hold exactly 3 numbers")
    if not isinstance(v, dict):
        raise ValueError("a texture expression must be a number, a 3-array or a node")
    tag = v.get("$")
    if tag == "TexOp":
        op, args = v.get("op") or "", v.get("args")
        arity = {"mix": 3, "smoothstep": 3, "clamp": 3, "remap": 3,
                 "mul": 2, "add": 2, "sub": 2}.get(op)
        if arity is None:
            raise ValueError(f"unknown texture operation `{op}`")
        if not (isinstance(args, list) and len(args) == arity):
            raise ValueError(f"the texture operation `{op}` takes {arity} arguments")
        if op in ("mix", "mul", "add", "sub"):
            return (op,) + tuple(build_tree(a, base_dir, notes, cache, depth + 1)
                                 for a in args)
        t = build_tree(args[0], base_dir, notes, cache, depth + 1)
        if not all(isinstance(b, (int, float)) and not isinstance(b, bool)
                   for b in args[1:]):
            raise ValueError(f"the bounds of the texture operation `{op}` must be numbers")
        lo, hi = float(args[1]), float(args[2])
        if op == "smoothstep" and lo == hi:
            raise ValueError("the texture operation `smoothstep` needs lo ≠ hi")
        return (op, t, lo, hi)
    if tag != "TextureDef":
        raise ValueError(f"a texture expression node has the unknown tag `{tag or ''}`")
    image = v.get("image")
    if not image:
        return ("leaf", spec_of(v, metric=False))
    decode = v.get("decode")
    if decode not in (None, "srgb", "linear"):
        raise ValueError(f"an image decode must be srgb or linear, not `{decode}`")
    filt = v.get("filter")
    if filt not in (None, "linear", "nearest"):
        raise ValueError(f"an image filter must be linear or nearest, not `{filt}`")
    decode, filt = decode or "srgb", filt or "linear"
    key = (image, decode)
    if key not in cache:
        got = _embedded_image(image, base_dir)
        if got is None:
            cache[key] = "the file is missing or is not a PNG"
        elif got[1] == "image/jpeg":
            cache[key] = "JPEG"
        else:
            try:
                cache[key] = ImageGrid(got[0], decode)
            except (ValueError, zlib.error) as e:
                cache[key] = str(e)
    got = cache[key]
    if isinstance(got, ImageGrid):
        return ("image", got, filt)
    if got == "JPEG":
        raise ValueError(_JPEG_MSG)
    notes.append(f"the image `{image[:60]}` did not load: {got}")
    return ("leaf", spec_of(v, metric=False))


def sample_tree(node, x: float, y: float):
    """`texbake::sample_node`: linear RGB at the region coordinate (x, y)."""
    k = node[0]
    if k == "const":
        return list(node[1])
    if k == "leaf":
        return _sample(node[1], x, y)
    if k == "image":
        return node[1].sample(node[2], x, y)
    if k in ("smoothstep", "clamp", "remap"):
        c, lo, hi = sample_tree(node[1], x, y), node[2], node[3]
        if k == "remap":
            return [lo + (hi - lo) * c[0], lo + (hi - lo) * c[1], lo + (hi - lo) * c[2]]
        v = luminance(c)
        if k == "clamp":
            return [min(max(v, lo), hi)] * 3
        u = min(max((v - lo) / (hi - lo), 0.0), 1.0)
        return [u * u * (3.0 - 2.0 * u)] * 3
    a, b = sample_tree(node[1], x, y), sample_tree(node[2], x, y)
    if k == "mul":
        return [a[0] * b[0], a[1] * b[1], a[2] * b[2]]
    if k == "add":
        return [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
    if k == "sub":
        return [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
    return _mix3(a, b, luminance(sample_tree(node[3], x, y)))


def bake_tree(node, px: int = PX, color: bool = True) -> bytes:
    """`texbake::bake_node`: the same grid, supersampling and transfer as `bake`."""
    ss = 1 if px >= 1024 else SS
    n = float(ss * ss)
    enc = _srgb if color else _linear8
    out = bytearray()
    for j in range(px):
        for i in range(px):
            acc = [0.0, 0.0, 0.0]
            for sj in range(ss):
                for si in range(ss):
                    c = sample_tree(node, (i + (si + 0.5) / ss) / px, (j + (sj + 0.5) / ss) / px)
                    acc[0] += c[0]
                    acc[1] += c[1]
                    acc[2] += c[2]
            out += bytes(enc(v / n) for v in acc)
    return bytes(out)


# ------------------------------------------------------------ tree cases ----

FIXTURE_DIR = os.path.join(REPO, "rust", "aitna-core", "tests", "png_fixtures")
VALUE_TOL = 1e-9           # a point sample: the two sides run the same arithmetic
TREE_PX = 48               # the bake grid of a tree case
COHERENCE_TOL = 1e-12      # plan §2.7 / §13


def _png_rgb8(w: int, h: int, rgb: bytes) -> bytes:
    """A filter-0 8-bit RGB PNG, for the cases that carry their image inline."""
    def chunk(kind, body):
        return (len(body).to_bytes(4, "big") + kind + body
                + (zlib.crc32(kind + body) & 0xFFFFFFFF).to_bytes(4, "big"))
    raw = b"".join(b"\x00" + rgb[y * w * 3:(y + 1) * w * 3] for y in range(h))
    ihdr = w.to_bytes(4, "big") + h.to_bytes(4, "big") + bytes((8, 2, 0, 0, 0))
    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", ihdr)
            + chunk(b"IDAT", zlib.compress(raw, 9)) + chunk(b"IEND", b""))


def _tiny_uri() -> str:
    """The 2 x 2 image: black, white / grey 128, (64, 0, 255), row 0 first."""
    rgb = bytes((0, 0, 0, 255, 255, 255, 128, 128, 128, 64, 0, 255))
    return "data:image/png;base64," + base64.b64encode(_png_rgb8(2, 2, rgb)).decode()


def _tree_points() -> list[list[float]]:
    pts = [[0.0137 + i * 0.0931, 0.0291 + j * 0.1377] for i in range(11) for j in range(7)]
    # Texel centres and midpoints of the 2 x 2 image, and points that wrap.
    pts += [[0.25, 0.25], [0.75, 0.25], [0.25, 0.75], [0.75, 0.75], [0.5, 0.25],
            [0.5, 0.5], [0.25, 0.5], [1.25, 0.25], [-0.75, 0.25], [2.6, -1.3],
            [0.01, 0.99], [0.99, 0.01]]
    return pts


def _leaf(pat, scale, colors=None, **kw):
    d = {"$": "TextureDef", "pattern": pat, "scale": scale, "colours": colors or []}
    d.update(kw)
    return d


def _img(path, decode=None, filt=None):
    d = {"$": "TextureDef", "image": path}
    if decode is not None:
        d["decode"] = decode
    if filt is not None:
        d["filter"] = filt
    return d


def _mix(a, b, m):
    return {"$": "TexOp", "op": "mix", "args": [a, b, m]}


def _op(op, *args):
    return {"$": "TexOp", "op": op, "args": list(args)}


def _raw(pat, scale):
    """`pattern(pat, scale: s)`: the colourless leaf with range (0, 1)."""
    return _leaf(pat, scale, range=[0, 1])


def tree_cases() -> list[dict]:
    """The case table. Each case is `name`, `tree`, and `expect_error` (the exact
    text both sides must give) or nothing. Cases that name a file read it from
    `FIXTURE_DIR`."""
    ca, cb = [0.9, 0.2, 0.1], [0.05, 0.4, 0.7]
    tiny = _tiny_uri()
    cases = [
        {"name": "const_grey", "tree": 0.25},
        {"name": "const_rgb", "tree": [0.1, 0.5, 0.9]},
        {"name": "mix_const_grey_mask", "tree": _mix(ca, cb, 0.25)},
        {"name": "mix_no_clamp", "tree": _mix(ca, cb, 2.0)},
        {"name": "mix_coloured_mask", "tree": _mix(0, 1, [1.0, 0.0, 0.0])},
        {"name": "mix_pattern_mask", "tree": _mix(
            _leaf("checker", 4, [ca, cb]), _leaf("voronoi", 3, [cb, ca]), _leaf("noise", 5))},
        {"name": "mix_two_frequencies", "tree": _mix(
            _leaf("checker", 2, [[1, 1, 1], [0, 0, 0]]),
            _leaf("checker", 8, [[1, 1, 1], [0, 0, 0]]), 0.5)},
        {"name": "mix_nested", "tree": _mix(
            _mix(ca, cb, _leaf("wave", 6)), _leaf("dots", 5, [cb, ca]),
            _mix(0.0, 1.0, _leaf("noise", 3)))},
        {"name": "mix_pitch_leaf", "tree": _mix(
            ca, cb, {"$": "TextureDef", "pattern": "noise", "pitch": 0.25, "colours": []})},
        {"name": "coherence_leaf", "tree": _leaf("wave", 8, [ca, cb])},
        {"name": "coherence_mix", "tree": _mix(
            ca, cb, {"$": "TextureDef", "pattern": "wave", "scale": 8, "range": [0, 1],
                     "colours": []})},
    ]
    # step 2: the ring operations and the point functions
    noise, wave = _raw("noise", 4), _raw("wave", 6)
    cases += [
        {"name": "mul_scalar_by_colour", "tree": _op("mul", 0.5, _leaf("checker", 4, [ca, cb]))},
        {"name": "mul_colour_by_scalar_field", "tree": _op("mul", ca, noise)},
        {"name": "mul_two_scalar_fields", "tree": _op("mul", noise, wave)},
        {"name": "add_colours", "tree": _op("add", cb, _leaf("voronoi", 3, [ca, cb]))},
        {"name": "add_scalar_offset", "tree": _op("add", 0.2, _op("mul", 0.5, noise))},
        {"name": "sub_from_one", "tree": _op("sub", 1, wave)},
        {"name": "sub_unbounded", "tree": _op("sub", noise, 2.5)},
        {"name": "smoothstep_hard_mask", "tree": _op("smoothstep", noise, 0.45, 0.55)},
        {"name": "smoothstep_inverted", "tree": _op("smoothstep", noise, 0.6, 0.4)},
        {"name": "smoothstep_of_a_colour_tuple", "tree": _op("smoothstep", [1.0, 0.0, 0.0], 0.1, 0.3)},
        {"name": "smoothstep_of_an_image", "tree": _op("smoothstep", _img(tiny, "linear", "nearest"), 0.2, 0.8)},
        {"name": "clamp_a_remap", "tree": _op("clamp", _op("remap", noise, -0.5, 1.5), 0, 1)},
        {"name": "clamp_swapped_bounds", "tree": _op("clamp", noise, 0.7, 0.3)},
        {"name": "remap_a_colour_leaf", "tree": _op("remap", _leaf("checker", 4, [ca, cb]), 0.2, 0.8)},
        {"name": "remap_inverts", "tree": _op("remap", wave, 1, 0)},
        {"name": "mix_by_a_hard_mask", "tree": _mix(ca, cb, _op("smoothstep", noise, 0.45, 0.55))},
        {"name": "law_range_leaf", "tree": _leaf("wave", 6, range=[0.22, 0.4])},
        {"name": "law_remap_leaf", "tree": _op("remap", wave, 0.22, 0.4)},
        {"name": "law_noise_range_leaf", "tree": _leaf("noise", 4, range=[0.35, 0.6])},
        {"name": "law_noise_remap_leaf", "tree": _op("remap", noise, 0.35, 0.6)},
    ]
    for dec in ("srgb", "linear"):
        for filt in ("linear", "nearest"):
            cases.append({"name": f"image_tiny_{dec}_{filt}", "tree": _img(tiny, dec, filt)})
    cases += [
        {"name": "image_tiny_defaults", "tree": _img(tiny)},
        {"name": "image_tiny_null_settings", "tree": {**_img(tiny), "decode": None, "filter": None}},
        {"name": "image_as_mask", "tree": _mix(ca, cb, _img(tiny, "linear", "nearest"))},
        {"name": "image_as_colour", "tree": _mix(_img(tiny, "srgb", "linear"), cb, 0.5)},
    ]
    for fx in ("dynamic.png", "filter_mixed.png", "filter_paeth.png", "gray8.png",
               "graya8.png", "rgba8.png", "rgb16.png", "palette8.png"):
        for dec, filt in (("srgb", "linear"), ("linear", "nearest")):
            cases.append({"name": f"image_{fx[:-4]}_{dec}_{filt}", "tree": _img(fx, dec, filt)})
    cases += [
        {"name": "image_dynamic_mixed_with_pattern", "tree": _mix(
            _img("dynamic.png", "srgb", "linear"), _leaf("checker", 4, [ca, cb]),
            _img("filter_sub.png", "linear", "linear"))},
        {"name": "image_missing_marker", "tree": _img("no/such/file.png"), "notes": 1},
        {"name": "image_corrupt_marker", "tree": _img("interlaced.png"), "notes": 1},
        {"name": "image_depth4_marker", "tree": _img("palette4.png"), "notes": 1},
        {"name": "error_unknown_op",
         "tree": {"$": "TexOp", "op": "hadamard", "args": [[1, 0, 0], [0, 1, 0]]},
         "expect_error": "unknown texture operation `hadamard`"},
        {"name": "error_mul_arity", "tree": _op("mul", 0.5),
         "expect_error": "the texture operation `mul` takes 2 arguments"},
        {"name": "error_smoothstep_arity", "tree": _op("smoothstep", 0.5, 0.2),
         "expect_error": "the texture operation `smoothstep` takes 3 arguments"},
        {"name": "error_smoothstep_zero_width", "tree": _op("smoothstep", _raw("noise", 4), 0.5, 0.5),
         "expect_error": "the texture operation `smoothstep` needs lo ≠ hi"},
        {"name": "error_clamp_bound_not_a_number", "tree": _op("clamp", 0.5, 0, [1, 1, 1]),
         "expect_error": "the bounds of the texture operation `clamp` must be numbers"},
        {"name": "error_mix_arity", "tree": {"$": "TexOp", "op": "mix", "args": [0, 1]},
         "expect_error": "the texture operation `mix` takes 3 arguments"},
        {"name": "error_jpeg",
         "tree": _mix(0, 1, _img("data:image/jpeg;base64," + base64.b64encode(
             b"\xff\xd8\xff\xe0\x00\x00").decode())),
         "expect_error": _JPEG_MSG},
        {"name": "error_bad_decode", "tree": _img(tiny, "gamma"),
         "expect_error": "an image decode must be srgb or linear, not `gamma`"},
        {"name": "error_bad_filter", "tree": _img(tiny, "srgb", "cubic"),
         "expect_error": "an image filter must be linear or nearest, not `cubic`"},
    ]
    return cases


def grade_tree_case(case: dict, rec: dict | None, py_node, py_err: str | None):
    """(verdict, why) for one case. `rec` is the Rust record for it."""
    want_err = case.get("expect_error")
    if rec is None:
        return "FAIL", "the Rust side returned no record"
    if want_err is not None:
        if py_err != want_err:
            return "FAIL", f"Python error {py_err!r}, wanted {want_err!r}"
        if rec.get("error") != want_err:
            return "FAIL", f"Rust error {rec.get('error')!r}, wanted {want_err!r}"
        return "PASS", ""
    if py_err is not None:
        return "FAIL", f"the Python builder refused a good tree: {py_err}"
    if "error" in rec:
        return "FAIL", f"the Rust builder refused a good tree: {rec['error']}"
    pts = case["points"]
    vals = rec["values"]
    if len(vals) != len(pts):
        return "FAIL", f"{len(vals)} values for {len(pts)} points"
    worst = 0.0
    for (x, y), got in zip(pts, vals):
        ref = sample_tree(py_node, x, y)
        worst = max(worst, max(abs(a - b) for a, b in zip(ref, got)))
    if worst > VALUE_TOL:
        return "FAIL", f"a point sample differs by {worst:.3g} (limit {VALUE_TOL})"
    if "notes" in case and len(rec.get("notes", [])) != case["notes"]:
        return "FAIL", f"{len(rec.get('notes', []))} note(s) from Rust, wanted {case['notes']}"
    raster = base64.b64decode(rec["rgb"])
    ref = bake_tree(py_node, rec["w"], True)
    s, m = ssim(ref, raster, rec["w"], rec["h"]), mae(ref, raster)
    if s < SSIM_MIN:
        return "FAIL", f"SSIM {s:.5f} < {SSIM_MIN}"
    if m > MAE_MAX:
        return "FAIL", f"MAE {m:.3f} > {MAE_MAX} code values"
    return "PASS", ""


def run_trees(binary: str) -> list[tuple[str, str, str]]:
    """Grade the tree table: [(name, verdict, why)]. One Rust process runs
    every case."""
    import tempfile
    cases = tree_cases()
    pts = _tree_points()
    for c in cases:
        c["points"] = pts
        c["px"] = TREE_PX
        c["color"] = True
    with tempfile.TemporaryDirectory() as td:
        path = os.path.join(td, "cases.json")
        with open(path, "w") as fh:
            json.dump({"base_dir": FIXTURE_DIR,
                       "cases": [{k: c[k] for k in ("name", "tree", "points", "px", "color")}
                                 for c in cases]}, fh)
        proc = subprocess.run([binary, "textures", "--tree", path], cwd=REPO,
                              capture_output=True, text=True, timeout=600)
    try:
        recs = {r["name"]: r for r in json.loads(proc.stdout.strip())["cases"]}
    except (json.JSONDecodeError, KeyError, ValueError):
        return [(c["name"], "FAIL", f"no usable Rust output: {(proc.stderr or proc.stdout)[:200]}")
                for c in cases]
    out = []
    by_name = {}
    for c in cases:
        py_node = py_err = None
        notes: list[str] = []
        try:
            py_node = build_tree(c["tree"], FIXTURE_DIR, notes)
            if "notes" in c and len(notes) != c["notes"]:
                py_err = f"{len(notes)} note(s) from Python, wanted {c['notes']}"
        except ValueError as e:
            py_err = str(e)
        verdict, why = grade_tree_case(c, recs.get(c["name"]), py_node, py_err)
        by_name[c["name"]] = (py_node, recs.get(c["name"]))
        out.append((c["name"], verdict, why))
    # Two laws, each between two cases that must be equal on EACH side, not
    # only across the two. The coherence law (plan §2.7): a two-tone leaf is the
    # mix of its colours by the raw field. The remap law (plan §13): `range:` on
    # a leaf is `remap` of the raw field.
    for law, left, right in (("coherence_law", "coherence_leaf", "coherence_mix"),
                             ("remap_law", "law_range_leaf", "law_remap_leaf"),
                             ("remap_law_noise", "law_noise_range_leaf", "law_noise_remap_leaf")):
        why = ""
        try:
            (pl, rl), (pm, rm) = by_name[left], by_name[right]
            for (x, y), a, b in zip(pts, rl["values"], rm["values"]):
                if max(abs(u - v) for u, v in zip(a, b)) > COHERENCE_TOL:
                    why = f"Rust: {left} and {right} differ at ({x}, {y})"
                    break
                if max(abs(u - v) for u, v in zip(sample_tree(pl, x, y),
                                                  sample_tree(pm, x, y))) > COHERENCE_TOL:
                    why = f"Python: {left} and {right} differ at ({x}, {y})"
                    break
        except (KeyError, TypeError):
            why = f"a case of {law} returned no values"
        out.append((law, "FAIL" if why else "PASS", why))
    return out


# ============================================================ the harvest ==

def target_files() -> list[str]:
    files: set[str] = set()
    for g in TARGET_GLOBS:
        files |= set(glob.glob(os.path.join(REPO, g), recursive=True))
    return sorted(os.path.relpath(f, REPO) for f in files)


def python_texture_defs(rel: str) -> tuple[list[dict], str | None]:
    """Every `TextureDef` the PYTHON front end's IR carries for this asset, in
    wire order. This is the COVERAGE half of the gate: it is an independent
    harvest, so a Rust envelope that silently drops a texture fails here even
    though every raster it DID emit scores 1.0."""
    import contextlib
    import io

    from aitna import ir as IR
    from aitna import parser_postfreeze as PP
    from aitna.bpy import geo as G
    try:
        with open(os.path.join(REPO, rel)) as fh:
            src = fh.read()
        prog = PP.parse(src)
        shapes = [st for st in prog if type(st).__name__ == "ShapeDef"]
        if not shapes:
            return [], "no top-level shape"
        stem = os.path.basename(rel)[:-len(".aitna")]
        sd = next((s for s in shapes if s.name == stem), shapes[-1])
        # `compile_ir` narrates its per-part SKIPs on stdout. Those belong to
        # the front end's own report, not to this gate's — a swallowed line here
        # is not a swallowed diagnostic, `ir_equiv` reads the same skips.
        with contextlib.redirect_stdout(io.StringIO()):
            asset = IR.asset_to_json(IR.compile_ir(sd, program=prog))
    except Exception as e:                       # noqa: BLE001 — any front-end refusal
        return [], f"{type(e).__name__}: {e}"
    out = []
    for f in asset.get("finishes", []):
        mats = [f.get("material")] + list(f.get("cycle") or [])
        for m in mats:
            if not isinstance(m, dict):
                continue
            for ch in ("base_colour", "metallic", "roughness", "emission"):
                d = m.get(ch)
                if isinstance(d, dict) and d.get("$") == "TextureDef":
                    out.append({"channel": ch, "def": d})
            if m.get("flow") is not None:
                # a 4.0 wire writes an unstated `flow_width` as null (plan §6);
                # the consumer completes it from the channel table.
                fw = m.get("flow_width")
                out.append({"channel": "flow",
                            "def": {"flow": m["flow"],
                                    "flow_width": (G.MATERIAL_DEFAULTS["flow_width"]
                                                   if fw is None else fw)}})
    return out, None


def rust_textures(binary: str, files: list[str]) -> dict[str, dict]:
    """`aitna textures --json` over the corpus, keyed by repo-relative path.

    One subprocess PER FILE — unlike `mesh_equiv`/`material_equiv`/`anim_equiv`,
    which each drive one whole-corpus subprocess. `AITNA_TEXTURE_EQUIV_RUST_JSON`
    (below, in `run`) is the opt-in escape from that cost: a caller who already
    has an `aitna textures --json <dir>` NDJSON dump (one process, all files —
    `grammar_freeze/shared_dump.py` builds one) points this at it instead."""
    out: dict[str, dict] = {}
    for rel in files:
        try:
            proc = subprocess.run([binary, "textures", "--json", rel],
                                  cwd=REPO, capture_output=True, text=True,
                                  timeout=300)
        except subprocess.TimeoutExpired:
            out[rel] = {"error": "timeout"}
            continue
        line = proc.stdout.strip()
        if not line:
            out[rel] = {"error": (proc.stderr or "no output").strip()[:200]}
            continue
        try:
            out[rel] = json.loads(line)
        except json.JSONDecodeError as e:
            out[rel] = {"error": f"malformed envelope: {e}"}
    return out


def parse_textures_ndjson(lines) -> dict[str, dict]:
    """The `aitna textures --json <dir>` NDJSON contract -> {rel: envelope},
    the same shape `rust_textures` returns from its per-file calls. Shared by
    the `AITNA_TEXTURE_EQUIV_RUST_JSON` file path below."""
    out: dict[str, dict] = {}
    for ln in lines:
        try:
            env = json.loads(ln)
        except json.JSONDecodeError:
            continue
        rel = env.get("path")
        if rel is None:
            continue
        out[rel] = env
    return out


# ================================================================ the grade ==

def grade_one(rec: dict) -> tuple[str, str, float, float]:
    """(verdict, why, ssim, mae) for one Rust texture record.

    The record ECHOES the `TextureDef` it baked, so the reference is a pure
    function of the record itself. The IR wire is already gated byte-exact
    between the two implementations (`ir_equiv`), so an echo that does not match
    the Python harvest is a WIRE failure, and `python_texture_defs` catches it
    on the coverage side rather than here."""
    kind = rec.get("kind")
    if kind == "image":
        return "SKIP", "an author's own image — not this rasterizer's raster", 1.0, 0.0
    if "png" not in rec:
        return "FAIL", "no raster emitted", 0.0, 255.0
    try:
        w, h, px = decode_png(base64.b64decode(rec["png"]))
    except Exception as e:                       # noqa: BLE001
        return "FAIL", f"PNG will not decode: {e}", 0.0, 255.0
    raw = base64.b64decode(rec["rgb"])
    if px != raw:
        return "FAIL", "the PNG does not round-trip to the raster it encodes", 0.0, 255.0
    if (w, h) != (rec.get("w"), rec.get("h")):
        return "FAIL", f"PNG says {w}x{h}, the record says {rec.get('w')}x{rec.get('h')}", 0.0, 255.0

    d = rec["def"]
    if kind == "flow":
        ref = bake_flow(float(d["flow"]), float(d["flow_width"]), w)
    else:
        spec = spec_of(d)
        if spec["kind"] != kind:
            return "FAIL", f"kind {kind} != reference {spec['kind']}", 0.0, 255.0
        ref = bake(spec, w, bool(rec.get("color", True)))
    s = ssim(ref, px, w, h)
    m = mae(ref, px)
    if s < SSIM_MIN:
        return "FAIL", f"SSIM {s:.5f} < {SSIM_MIN}", s, m
    if m > MAE_MAX:
        return "FAIL", f"MAE {m:.3f} > {MAE_MAX} code values", s, m
    return "PASS", "", s, m


def run(only: str | None, verbose: bool, timing: gate_timing.Table | None = None) -> dict:
    files = [f for f in target_files() if only is None or only in f]

    # A pre-baked `aitna textures --json <dir>` dump (one process, whole
    # corpus) — the opt-in path `grammar_freeze/shared_dump.py` drives so a
    # four-gate sweep spawns the rasterizer once instead of once per asset.
    # The default path below (no env var) is UNCHANGED: one subprocess per file.
    binary = rust_bin.resolve()
    if binary is None:
        print("texture_equiv: no `aitna` binary — build it first:\n"
              "    cd rust && cargo build -p aitna-cli", file=sys.stderr)
        sys.exit(2)
    try:
        rust_bin.assert_fresh(binary, "texture_equiv")
    except rust_bin.StaleBinary as e:
        print(f"texture_equiv: {e}", file=sys.stderr)
        sys.exit(2)
    from_file = os.environ.get("AITNA_TEXTURE_EQUIV_RUST_JSON")
    if from_file:
        with open(from_file) as fh:
            envs = parse_textures_ndjson(ln for ln in fh if ln.strip())
        print(f"candidate textures from {from_file} "
              f"(AITNA_TEXTURE_EQUIV_RUST_JSON), not from the Rust CLI")
    else:
        envs = rust_textures(binary, files)

    if timing is not None:
        for rel, env in envs.items():
            ms = env.get("ms") if isinstance(env, dict) else None
            if isinstance(ms, (int, float)):
                timing.rust_ms[rel] = float(ms)

    counts = {"PASS": 0, "FAIL": 0, "SKIP": 0}
    asset_errors = 0
    coverage_fail = 0
    rows: list[tuple[str, str, str, str, float, float]] = []
    worst = (1.0, "", "")
    for rel in files:
        with contextlib.ExitStack() as stack:
            if timing is not None:
                stack.enter_context(timing.time_compare(rel))
            env = envs.get(rel) or {"error": "no envelope"}
            pyd, pyerr = python_texture_defs(rel)
            if "error" in env:
                # A front end that ALSO refuses the asset is not a texture
                # failure: nothing to rasterize, `ir_equiv` owns the disagreement.
                if pyerr is None and pyd:
                    coverage_fail += 1
                    rows.append((rel, "-", "COVERAGE",
                                 f"the Rust side refused an asset with {len(pyd)} "
                                 f"texture(s): {env['error']}", 0.0, 255.0))
                else:
                    asset_errors += 1
                continue
            recs = env.get("textures", [])
            if pyerr is None and len(recs) != len(pyd):
                coverage_fail += 1
                rows.append((rel, "-", "COVERAGE",
                             f"the Python harvest found {len(pyd)} texture(s), the "
                             f"Rust envelope carries {len(recs)}", 0.0, 255.0))
            for rec in recs:
                verdict, why, s, m = grade_one(rec)
                counts[verdict] += 1
                name = f"{rec.get('kind')}[{rec.get('channel')}]"
                if verdict != "PASS" or verbose:
                    rows.append((rel, name, verdict, why, s, m))
                if verdict == "PASS" and s < worst[0]:
                    worst = (s, rel, name)

    # The texture trees and the image leaves: one Rust process, one table.
    if only is None or "tree" in only:
        for name, verdict, why in run_trees(binary):
            counts[verdict] += 1
            if verdict != "PASS" or verbose:
                rows.append(("<texture trees>", name, verdict, why, 1.0, 0.0))

    return {"counts": counts, "asset_errors": asset_errors,
            "coverage_fail": coverage_fail, "rows": rows, "worst": worst,
            "assets": len(files)}


# ================================================================ selftest ==

def selftest() -> list[str]:
    """Sabotage: the metric must REFUSE a raster that is wrong in each of the
    ways a rasterizer actually goes wrong. A gate that cannot fail is not a
    gate."""
    fails: list[str] = []

    def case(name: str, a: bytes, b: bytes, w: int, want_fail: bool):
        s = ssim(a, b, w, w)
        m = mae(a, b)
        bad = s < SSIM_MIN or m > MAE_MAX
        if bad != want_fail:
            fails.append(f"{name}: SSIM {s:.5f} MAE {m:.3f} — "
                         f"{'expected a FAIL' if want_fail else 'expected a PASS'}")

    w = 64
    ck = spec_of({"pattern": "checker", "scale": 6.0, "colours": []})
    ref = bake(ck, w)

    # The control: the same bake twice must score exactly 1.
    case("a re-bake of the same spec", ref, bake(ck, w), w, False)

    # 1. wrong GRAIN — the single most likely port defect (a dropped π, a scale
    #    applied twice).
    case("scale 6 vs scale 7", ref,
         bake(spec_of({"pattern": "checker", "scale": 7.0, "colours": []}), w), w, True)

    # 2. wrong PHASE — a half-cell offset, which a mean-only metric misses.
    off = bytearray(len(ref))
    cell = w // 6
    for y in range(w):
        for x in range(w):
            sx = (x + cell // 2) % w
            off[(y * w + x) * 3:(y * w + x) * 3 + 3] = ref[(y * w + sx) * 3:(y * w + sx) * 3 + 3]
    case("a half-cell phase shift", ref, bytes(off), w, True)

    # 3. wrong PATTERN, same two tones.
    case("checker vs grid", ref,
         bake(spec_of({"pattern": "grid", "scale": 6.0, "colours": []}), w), w, True)

    # 4. wrong HUE, same structure — the case a luminance-only SSIM scores 1.0.
    hue = bytearray(ref)
    for i in range(0, len(hue), 3):
        hue[i], hue[i + 2] = hue[i + 2], hue[i]
    two = spec_of({"pattern": "checker", "scale": 6.0,
                   "colours": [[0.9, 0.2, 0.1], [0.1, 0.2, 0.9]]})
    a = bake(two, w)
    b = bytearray(a)
    for i in range(0, len(b), 3):
        b[i], b[i + 2] = b[i + 2], b[i]
    case("red/blue swapped", a, bytes(b), w, True)

    # 5. a small UNIFORM shift — SSIM alone is nearly blind to it, so this pins
    #    that the MAE guard is doing its job.
    lift = bytes(min(255, v + 6) for v in ref)
    case("a +6 code-value lift", ref, lift, w, True)
    s_only = ssim(ref, lift, w, w)
    if s_only < SSIM_MIN:
        fails.append("the +6 lift case no longer proves the MAE guard is needed "
                     f"(SSIM alone already refuses it: {s_only:.5f})")

    # 6. the `range:` remap must move the image.
    case("range [0.3, 0.6] vs none", ref,
         bake(spec_of({"pattern": "checker", "scale": 6.0, "colours": [],
                       "range": [0.3, 0.6]}), w), w, True)

    # 7. the flow band must sit where the author put it.
    case("flow 0.25 vs flow 0.75", bake_flow(0.25, 0.2, w), bake_flow(0.75, 0.2, w),
         w, True)

    # 8. the sRGB transfer is not optional: a linear-encoded colour raster is a
    #    visible gamma error.
    case("sRGB vs linear encoding", ref, bake(ck, w, color=False), w, True)

    # The tree grader must tell a wrong evaluator from a right one. Each pair
    # below differs in ONE law of plan §2.3 to §2.6; the point samples must
    # separate them by far more than `VALUE_TOL`, or a port could drop the law
    # and the gate would stay green.
    pts = _tree_points()
    tiny = _tiny_uri()

    def tree_gap(a, b) -> float:
        na, nb = build_tree(a, FIXTURE_DIR, []), build_tree(b, FIXTURE_DIR, [])
        return max(max(abs(u - v) for u, v in zip(sample_tree(na, x, y), sample_tree(nb, x, y)))
                   for x, y in pts)

    for name, a, b, want_apart in (
        ("the same tree twice", _mix(0, 1, _leaf("noise", 5)), _mix(0, 1, _leaf("noise", 5)), False),
        ("luminance vs mean of a coloured mask",
         _mix(0, 1, [1.0, 0.0, 0.0]), _mix(0, 1, 1.0 / 3.0), True),
        ("srgb vs linear decode", _img(tiny, "srgb", "nearest"), _img(tiny, "linear", "nearest"), True),
        ("linear vs nearest filter", _img(tiny, "linear", "linear"), _img(tiny, "linear", "nearest"), True),
        ("mask 0.25 vs 0.5", _mix(0, 1, 0.25), _mix(0, 1, 0.5), True),
        ("one leaf frequency vs another", _leaf("checker", 4), _leaf("checker", 5), True),
    ):
        gap = tree_gap(a, b)
        if (gap > VALUE_TOL) != want_apart:
            fails.append(f"tree sampler, {name}: gap {gap:.3g} — "
                         f"{'expected them apart' if want_apart else 'expected them equal'}")
    case = {"name": "sabotage", "tree": _mix(0, 1, _leaf("noise", 5)), "points": pts}
    node = build_tree(case["tree"], FIXTURE_DIR, [])
    good = {"values": [sample_tree(node, x, y) for x, y in pts], "notes": [], "w": 16, "h": 16,
            "rgb": base64.b64encode(bake_tree(node, 16)).decode()}
    if grade_tree_case(case, good, node, None)[0] != "PASS":
        fails.append("the tree grader refuses a Rust record equal to the reference")
    bad = dict(good, values=[list(v) for v in good["values"]])
    bad["values"][3][1] += 1e-6
    if grade_tree_case(case, bad, node, None)[0] != "FAIL":
        fails.append("the tree grader accepts a point sample that is off by 1e-6")

    # The PNG decoder must reject what it cannot read, rather than return
    # plausible pixels.
    try:
        decode_png(b"not a png at all")
        fails.append("decode_png accepted bytes that are not a PNG")
    except ValueError:
        pass
    return fails


# ================================================================ baseline ==

def load_baseline() -> dict | None:
    try:
        with open(BASELINE_PATH) as fh:
            return json.load(fh)
    except (OSError, json.JSONDecodeError):
        return None


def write_baseline(res: dict) -> None:
    doc = {
        "_": "texture_equiv ratchet — the counts this gate refuses to regress. "
             "Regenerate DELIBERATELY: PYTHONPATH=. python3 "
             "grammar_freeze/texture_equiv.py --update-baseline",
        "pass": res["counts"]["PASS"],
        "fail": res["counts"]["FAIL"],
        "skip": res["counts"]["SKIP"],
        "coverage_fail": res["coverage_fail"],
        "asset_errors": res["asset_errors"],
    }
    with open(BASELINE_PATH, "w") as fh:
        json.dump(doc, fh, indent=2, sort_keys=True)
        fh.write("\n")


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[1])
    ap.add_argument("--gate", action="store_true",
                    help="grade the corpus against the pinned baseline")
    ap.add_argument("--selftest", action="store_true",
                    help="sabotage the metric and confirm it refuses")
    ap.add_argument("--update-baseline", action="store_true")
    ap.add_argument("--only", help="restrict to assets whose path holds this substring")
    ap.add_argument("--verbose", action="store_true")
    ap.add_argument("--timing-table", action="store_true",
                    help="print the 10 most expensive assets (rust ms + compare ms)")
    ap.add_argument("--timing-json", help="write per-asset timing JSON to this path")
    args = ap.parse_args()

    if args.selftest or not (args.gate or args.update_baseline):
        fails = selftest()
        for f in fails:
            print(f"  SELFTEST FAIL  {f}")
        print(f"selftest: {'FAILED' if fails else 'the metric refuses every sabotage'}")
        if args.selftest:
            return 1 if fails else 0

    fails = selftest()
    if fails:
        for f in fails:
            print(f"  SELFTEST FAIL  {f}")
        print("texture_equiv: the metric itself is broken — not grading anything.")
        return 2

    timing = gate_timing.Table() if (args.timing_table or args.timing_json) else None
    wall_start = time.monotonic()
    res = run(args.only, args.verbose, timing)
    if timing is not None:
        if args.timing_table:
            timing.print_table("texture_equiv")
        if args.timing_json:
            timing.write_json(args.timing_json, "texture_equiv",
                              time.monotonic() - wall_start)
    c = res["counts"]
    print(f"\ntexture_equiv over {res['assets']} assets")
    for rel, name, verdict, why, s, m in res["rows"]:
        tag = f"  {verdict:9s} {rel}::{name}"
        print(tag if not why else f"{tag}\n      {why}")
        if verdict == "PASS" and args.verbose:
            print(f"      SSIM {s:.6f}  MAE {m:.4f}")
    print(f"\n  PASS {c['PASS']}   FAIL {c['FAIL']}   SKIP {c['SKIP']}"
          f"   coverage-fail {res['coverage_fail']}"
          f"   asset-errors {res['asset_errors']}")
    if res["worst"][1]:
        print(f"  worst PASSING score: SSIM {res['worst'][0]:.6f} "
              f"({res['worst'][1]}::{res['worst'][2]})")

    if args.update_baseline:
        write_baseline(res)
        print(f"\n  baseline written to {os.path.relpath(BASELINE_PATH, REPO)}")
        return 0

    base = load_baseline()
    if base is None:
        print("\n  NO BASELINE — pin one deliberately:\n"
              "    PYTHONPATH=. python3 grammar_freeze/texture_equiv.py --update-baseline")
        return 1
    print("\n" + "-" * 72)
    print(f"BASELINE RATCHET  ({os.path.relpath(BASELINE_PATH, REPO)})")
    moved = []
    worse = []
    for key, now, worse_is in (("pass", c["PASS"], "lower"),
                               ("fail", c["FAIL"], "higher"),
                               ("skip", c["SKIP"], "higher"),
                               ("coverage_fail", res["coverage_fail"], "higher"),
                               ("asset_errors", res["asset_errors"], "higher")):
        was = base.get(key, 0)
        mark = "  <== MOVED" if now != was else ""
        print(f"  {key:16s} baseline {was:5d}   now {now:5d}{mark}")
        if now != was:
            moved.append(key)
            if (worse_is == "lower" and now < was) or (worse_is == "higher" and now > was):
                worse.append(f"{key}: {was} → {now}")
    if worse:
        print("\n  REGRESSION — texture parity got WORSE:")
        for w in worse:
            print(f"    * {w}")
        print("  Do NOT update the baseline to make this green.")
        return 1
    if moved:
        print("\n  IMPROVEMENT — better than the pinned baseline. Ratchet it in:")
        print("    PYTHONPATH=. python3 grammar_freeze/texture_equiv.py --update-baseline")
        return 1
    print("\n  GATE PASS — the baseline holds.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
