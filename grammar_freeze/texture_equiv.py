#!/usr/bin/env python3
"""
texture_equiv — the PROCEDURAL TEXTURE differential: the Rust rasterizer's baked
image against a reference image this file bakes in pure Python.

    PYTHONPATH=. python3 grammar_freeze/texture_equiv.py --gate
    PYTHONPATH=. python3 grammar_freeze/texture_equiv.py --selftest
    PYTHONPATH=. python3 grammar_freeze/texture_equiv.py --only tex_patterns --verbose
    PYTHONPATH=. python3 grammar_freeze/texture_equiv.py --update-baseline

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
scores a hue swap 1.0, and `colors:` is the field an author most often gets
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


def spec_of(tdef: dict) -> dict:
    """A `TextureDef` wire record reduced to what the rasterizer reads —
    `texbake::spec_from_def`. Returns None for an image-backed texture (the
    raster is the file's, not this rasterizer's)."""
    pitch = tdef.get("pitch")
    if pitch:
        scale = 1.0 / max(float(pitch), 1e-6)
    else:
        scale = max(float(tdef.get("scale") or 1.0), 1e-4)
    colors = [list(map(float, c)) for c in (tdef.get("colors") or []) if c]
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
    # R14: `range:` remaps the RAW field. With no `colors:` a stated range
    # replaces the five two-tone patterns' default grey ends, and the output
    # remap is not applied again — `texbake::spec_from_def`, same comment.
    if not two_tone and rng is not None and pat in ("checker", "grid", "dots",
                                                     "voronoi", "wave"):
        lo, hi = rng
        base, accent, rng = [lo, lo, lo], [hi, hi, hi], None
    # A `pitch:` leaf bakes a seamless METRIC tile — `texbake::metric_tile`.
    period, tile_m = 0, None
    if pitch and pat in _METRIC_TILE:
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
            for ch in ("base_color", "metallic", "roughness", "emission"):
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
    from_file = os.environ.get("AITNA_TEXTURE_EQUIV_RUST_JSON")
    if from_file:
        with open(from_file) as fh:
            envs = parse_textures_ndjson(ln for ln in fh if ln.strip())
        print(f"candidate textures from {from_file} "
              f"(AITNA_TEXTURE_EQUIV_RUST_JSON), not from the Rust CLI")
    else:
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
    ck = spec_of({"pattern": "checker", "scale": 6.0, "colors": []})
    ref = bake(ck, w)

    # The control: the same bake twice must score exactly 1.
    case("a re-bake of the same spec", ref, bake(ck, w), w, False)

    # 1. wrong GRAIN — the single most likely port defect (a dropped π, a scale
    #    applied twice).
    case("scale 6 vs scale 7", ref,
         bake(spec_of({"pattern": "checker", "scale": 7.0, "colors": []}), w), w, True)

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
         bake(spec_of({"pattern": "grid", "scale": 6.0, "colors": []}), w), w, True)

    # 4. wrong HUE, same structure — the case a luminance-only SSIM scores 1.0.
    hue = bytearray(ref)
    for i in range(0, len(hue), 3):
        hue[i], hue[i + 2] = hue[i + 2], hue[i]
    two = spec_of({"pattern": "checker", "scale": 6.0,
                   "colors": [[0.9, 0.2, 0.1], [0.1, 0.2, 0.9]]})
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
         bake(spec_of({"pattern": "checker", "scale": 6.0, "colors": [],
                       "range": [0.3, 0.6]}), w), w, True)

    # 7. the flow band must sit where the author put it.
    case("flow 0.25 vs flow 0.75", bake_flow(0.25, 0.2, w), bake_flow(0.75, 0.2, w),
         w, True)

    # 8. the sRGB transfer is not optional: a linear-encoded colour raster is a
    #    visible gamma error.
    case("sRGB vs linear encoding", ref, bake(ck, w, color=False), w, True)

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
