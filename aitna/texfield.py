"""The pattern kernels of the texture sort: ONE Python definition of each.

A procedural texture leaf (`texture(pattern: k, …)`) denotes a field. This
module holds the Python definition of every field the realizers draw. The Rust
twin is `rust/aitna-core/src/texbake.rs`; `grammar_freeze/texture_equiv.py`
grades the two against each other. The normative text is operational semantics
§ appearance, "The pattern kernels" (`spec/aitna_operational_semantics.md`).

Two readings of a leaf exist (composed-surface-appearance plan §5.1, ruling S1):

  * the SOLID reading `sample3`: a function of the texture-space position in
    the part's object space. A finish with `uv:box`, `uv:generated` or
    `uv:triplanar` gives a procedural leaf this reading.
  * the 2-D reading `sample2`: a function of a 2-D surface coordinate. A finish
    with `uv:chart` and a flush decal give a procedural leaf this reading.

Every function here takes an OPS object first. `SCALAR` evaluates one point
with Python floats and the stdlib. `numpy_ops(np)` evaluates an array of points
at once; the Blender reference bakes through it, with the numpy that Blender
ships (`aitna/bpy/bake.py`). The two run the same IEEE operations in the same
order, so they give the same values. This module itself imports no third-party
package.

The 3-D kernels use no transcendental function: integer hashing, `floor`, the
four basic operations and `sqrt`. Each of these is correctly rounded on every
IEEE platform, so the Rust and the Python fields agree bit for bit and a look
does not change between machines (plan §6.2). The 2-D kernels keep their
`sin`/`cos` (`texture_equiv`'s tolerance covers the last bit of a libm).
"""
from __future__ import annotations

import math

M32 = 0xFFFFFFFF
TAU = math.tau
PI = math.pi

# The relief of a `normal:` texture, in metres per unit of its height
# (`texbake::BUMP_RELIEF_M`). The height of a `normal:` leaf is its luminance, so
# a leaf with `range: (0, 1)` has a peak-to-peak relief of this many metres. The
# surface slope is this value times the gradient of the height per metre of the
# surface; it does not depend on the size of the part or on a bake resolution.
BUMP_RELIEF_M = 0.002


# ======================================================================= ops ==

class _ScalarOps:
    """One point, Python floats."""

    numpy = False

    @staticmethod
    def floor(x):
        return math.floor(x)

    @staticmethod
    def as_int(x):
        return int(x)

    @staticmethod
    def u32(a):
        return a & M32

    @staticmethod
    def take(table, i):
        return table[i]

    @staticmethod
    def select(c, a, b):
        return a if c else b

    @staticmethod
    def minimum(a, b):
        return a if a < b else b

    @staticmethod
    def maximum(a, b):
        return a if a > b else b

    @staticmethod
    def sqrt(x):
        return math.sqrt(x)

    @staticmethod
    def cos(x):
        return math.cos(x)

    @staticmethod
    def sin(x):
        return math.sin(x)

    @staticmethod
    def mod(a, n):
        return a % n

    @staticmethod
    def full(like, v):
        return v

    @staticmethod
    def any_of(*conds):
        return any(conds)


SCALAR = _ScalarOps()


class _NumpyOps:
    """An array of points, with the numpy module `np`."""

    numpy = True

    def __init__(self, np):
        self.np = np
        self._tables = {}

    def floor(self, x):
        return self.np.floor(x)

    def as_int(self, x):
        return x.astype(self.np.int64)

    def u32(self, a):
        np = self.np
        a = np.asarray(a)
        if a.dtype == np.uint64:
            return a & np.uint64(M32)
        return (a.astype(np.int64) & M32).astype(np.uint64)

    def take(self, table, i):
        t = self._tables.get(id(table))
        if t is None:
            t = self._tables[id(table)] = (table, self.np.asarray(table, dtype=float))
        return t[1][i.astype(self.np.int64)]

    def select(self, c, a, b):
        return self.np.where(c, a, b)

    def minimum(self, a, b):
        return self.np.minimum(a, b)

    def maximum(self, a, b):
        return self.np.maximum(a, b)

    def sqrt(self, x):
        return self.np.sqrt(x)

    def cos(self, x):
        return self.np.cos(x)

    def sin(self, x):
        return self.np.sin(x)

    def mod(self, a, n):
        return self.np.mod(a, n)

    def full(self, like, v):
        return self.np.full(self.np.shape(like), float(v))

    def any_of(self, *conds):
        out = conds[0]
        for c in conds[1:]:
            out = out | c
        return out


def numpy_ops(np):
    """The array OPS over the numpy module `np`."""
    return _NumpyOps(np)


# ===================================================================== hash ==

def _mul32(o, a, c):
    return o.u32(a * c) if not o.numpy else (a * o.np.uint64(c)) & o.np.uint64(M32)


def hash2(o, x, y):
    """The 2-D lattice hash: `u32` arithmetic, wrapping (`texbake::hash2`)."""
    h = _mul32(o, o.u32(x), 374761393) ^ _mul32(o, o.u32(y), 668265263)
    h = h ^ (h >> 13)
    h = _mul32(o, h, 1274126177)
    return h ^ (h >> 16)


def rand01(o, x, y, salt):
    """`hash2` of a salted cell, in [0, 1) (`texbake::rand01`)."""
    h = hash2(o, x + salt * 7919, y - salt * 104729)
    return h / 4294967296.0


def hash3(o, x, y, z):
    """The 3-D lattice hash (`texbake::hash3`). Each input is a lattice index
    read modulo 2³²."""
    h = (_mul32(o, o.u32(x), 374761393) ^ _mul32(o, o.u32(y), 668265263)
         ^ _mul32(o, o.u32(z), 2246822519))
    h = h ^ (h >> 13)
    h = _mul32(o, h, 1274126177)
    return h ^ (h >> 16)


def rand3(o, x, y, z, salt):
    """`hash3` of a salted cell, in [0, 1) (`texbake::rand3`)."""
    h = hash3(o, x + salt * 7919, y - salt * 104729, z + salt * 15731)
    return h / 4294967296.0


# ================================================================ 2-D field ==
# The 2-D reading. A statement-for-statement twin of `texbake::sample`.

def fade(t):
    return t * t * t * (t * (t * 6.0 - 15.0) + 10.0)


def _wrap(o, c, period):
    return o.mod(c, period) if period > 0 else c


def perlin2(o, x, y, period):
    xi, yi = o.floor(x), o.floor(y)
    fx, fy = x - xi, y - yi
    ix, iy = o.as_int(xi), o.as_int(yi)

    def grad(cx, cy, dx, dy):
        a = rand01(o, _wrap(o, cx, period), _wrap(o, cy, period), 1) * TAU
        return o.cos(a) * dx + o.sin(a) * dy

    u, v = fade(fx), fade(fy)
    n00 = grad(ix, iy, fx, fy)
    n10 = grad(ix + 1, iy, fx - 1.0, fy)
    n01 = grad(ix, iy + 1, fx, fy - 1.0)
    n11 = grad(ix + 1, iy + 1, fx - 1.0, fy - 1.0)
    a = n00 + u * (n10 - n00)
    b = n01 + u * (n11 - n01)
    return a + v * (b - a)


def fbm2(o, x, y, period):
    s = 0.0
    amp = 1.0
    norm = 0.0
    f = 1.0
    for octave in range(4):
        s = s + amp * perlin2(o, x * f, y * f, period << octave)
        norm += amp
        amp *= 0.5
        f *= 2.0
    return clamp01(o, 0.5 + 0.5 * s / norm)


def voronoi_f1_2(o, x, y, randomness, period):
    cx, cy = o.as_int(o.floor(x)), o.as_int(o.floor(y))
    best = None
    for dy in (-1, 0, 1):
        for dx in (-1, 0, 1):
            gx, gy = cx + dx, cy + dy
            hx, hy = _wrap(o, gx, period), _wrap(o, gy, period)
            px = gx + 0.5 + randomness * (rand01(o, hx, hy, 2) - 0.5)
            py = gy + 0.5 + randomness * (rand01(o, hx, hy, 3) - 0.5)
            d = (px - x) * (px - x) + (py - y) * (py - y)
            best = d if best is None else o.minimum(best, d)
    return o.sqrt(best)


def clamp01(o, x):
    return o.minimum(1.0, o.maximum(0.0, x))


def smoothstep(o, e0, e1, x):
    t = clamp01(o, (x - e0) / max(e1 - e0, 1e-12))
    return t * t * (3.0 - 2.0 * t)


def mix3(a, b, t):
    return [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t]


def _pick3(o, c, a, b):
    """`a` where `c` holds, else `b`, per component (two constant triples)."""
    return [o.select(c, a[0], b[0]), o.select(c, a[1], b[1]), o.select(c, a[2], b[2])]


def _finish(o, spec, c, like):
    """The `range:` remap, once, and constant components widened to `like`."""
    lohi = spec["range"]
    if lohi is not None:
        lo, hi = lohi
        c = [lo + (hi - lo) * v for v in c]
    if o.numpy:
        c = [v if hasattr(v, "shape") and v.shape == o.np.shape(like) else o.full(like, 0.0) + v
             for v in c]
    return c


def sample2(o, spec, x, y, phase=0.0):
    """The 2-D reading of a leaf at `(x, y)`: linear RGB (`texbake::sample`). `phase` is
    that of `sample3`."""
    s = spec["scale"]
    base, accent = spec["base"], spec["accent"]
    k = spec["kind"]
    if k in ("checker", "missing_texture"):
        same = o.mod(o.floor(x * s), 2) == o.mod(o.floor(y * s), 2)
        c = _pick3(o, same, base, accent)
    elif k == "grid":
        m = 0.04
        fx, fy = o.mod(x * s, 1.0), o.mod(y * s, 1.0)
        line = o.any_of(fx < m, fx > 1 - m, fy < m, fy > 1 - m)
        c = _pick3(o, line, accent, base)
    elif k == "dots":
        d = voronoi_f1_2(o, x * s, y * s, 0.35, spec["period"])
        c = mix3(base, accent, 1.0 - smoothstep(o, 0.26, 0.34, d))
    elif k == "voronoi":
        d = clamp01(o, voronoi_f1_2(o, x * s, y * s, 1.0, spec["period"]))
        c = mix3(base, accent, d)
    elif k == "wave":
        f = 0.5 + 0.5 * o.sin(x * s * 20.0 / PI + 2.0 * PI * phase)
        c = mix3(base, accent, clamp01(o, f))
    elif k == "rings":                                        # about the middle of the region
        dx, dy = (x - 0.5) * s, (y - 0.5) * s
        f = saw(o, o.sqrt(dx * dx + dy * dy) + phase)
        c = mix3(base, accent, f) if spec["two_tone"] else [f, f, f]
    elif k == "noise":
        f = fbm2(o, x * s, y * s, spec["period"])
        c = mix3(base, accent, f) if spec["two_tone"] else [f, f, f]
    else:                                                     # gradient
        f = clamp01(o, x * s)
        c = mix3(base, accent, f) if spec["two_tone"] else [f, f, f]
    return _finish(o, spec, c, x)


# ================================================================ 3-D field ==
# The SOLID reading (composed-surface-appearance plan §5, §6.2). The normative
# text is operational semantics § appearance, "The pattern kernels".

# The twelve edge directions of the cube, the gradient set of the 3-D noise.
GX = (1, -1, 1, -1, 1, -1, 1, -1, 0, 0, 0, 0)
GY = (1, 1, -1, -1, 0, 0, 0, 0, 1, -1, 1, -1)
GZ = (0, 0, 0, 0, 1, 1, -1, -1, 1, 1, -1, -1)

# The gain of the 3-D fBm about 1/2. It gives the 3-D fBm the standard deviation
# of the 2-D one (about 0.067), so a threshold an author set on `noise`, such as
# `smoothstep(pattern(noise, …), 0.54, 0.56)`, covers about the same area.
FBM3_GAIN = 0.4

# The lattice offset of the lattice kernels. A face of a box lies on a lattice
# plane of the bbox-normalized coordinate at every whole `scale:`. With the
# offset that face cuts each cell at its middle, so the field on it does not
# depend on the last bit of a coordinate.
LATTICE_OFFSET = 0.5

# One `wave` period per `10 s / π²` units: the band frequency of `sin(20 s x / π)`
# in the 2-D reading.
WAVE_CYCLES = 10.0 / (PI * PI)


def _fin(o, h):
    """The finalizer of `hash3`: the mixing after the three products."""
    h = h ^ (h >> 13)
    h = _mul32(o, h, 1274126177)
    return h ^ (h >> 16)


def _perlin3_np(o, x, y, z):
    """`perlin3` over arrays, with each axis's hash product computed once per
    lattice index. The integers are those of `hash3`, so the result is the same
    to the last bit."""
    xi, yi, zi = o.floor(x), o.floor(y), o.floor(z)
    fx, fy, fz = x - xi, y - yi, z - zi
    ix, iy, iz = o.as_int(xi), o.as_int(yi), o.as_int(zi)
    hx = [_mul32(o, o.u32(ix + a), 374761393) for a in (0, 1)]
    hy = [_mul32(o, o.u32(iy + a), 668265263) for a in (0, 1)]
    hz = [_mul32(o, o.u32(iz + a), 2246822519) for a in (0, 1)]
    gx = o.np.asarray(GX, dtype=float)
    gy = o.np.asarray(GY, dtype=float)
    gz = o.np.asarray(GZ, dtype=float)

    def g(a, b, c, dx, dy, dz):
        k = (_fin(o, hx[a] ^ hy[b] ^ hz[c]) % 12).astype(o.np.int64)
        return gx[k] * dx + gy[k] * dy + gz[k] * dz

    u, v, w = fade(fx), fade(fy), fade(fz)
    x00 = _lerp(g(0, 0, 0, fx, fy, fz), g(1, 0, 0, fx - 1.0, fy, fz), u)
    x10 = _lerp(g(0, 1, 0, fx, fy - 1.0, fz), g(1, 1, 0, fx - 1.0, fy - 1.0, fz), u)
    x01 = _lerp(g(0, 0, 1, fx, fy, fz - 1.0), g(1, 0, 1, fx - 1.0, fy, fz - 1.0), u)
    x11 = _lerp(g(0, 1, 1, fx, fy - 1.0, fz - 1.0),
                g(1, 1, 1, fx - 1.0, fy - 1.0, fz - 1.0), u)
    return _lerp(_lerp(x00, x10, v), _lerp(x01, x11, v), w)


def perlin3(o, x, y, z):
    """Gradient noise on the unit lattice of ℝ³, in about [-1, 1]
    (`texbake::perlin3`)."""
    if o.numpy:
        return _perlin3_np(o, x, y, z)
    xi, yi, zi = o.floor(x), o.floor(y), o.floor(z)
    fx, fy, fz = x - xi, y - yi, z - zi
    ix, iy, iz = o.as_int(xi), o.as_int(yi), o.as_int(zi)

    def g(a, b, c, dx, dy, dz):
        k = hash3(o, ix + a, iy + b, iz + c) % 12
        return o.take(GX, k) * dx + o.take(GY, k) * dy + o.take(GZ, k) * dz

    u, v, w = fade(fx), fade(fy), fade(fz)
    x00 = _lerp(g(0, 0, 0, fx, fy, fz), g(1, 0, 0, fx - 1.0, fy, fz), u)
    x10 = _lerp(g(0, 1, 0, fx, fy - 1.0, fz), g(1, 1, 0, fx - 1.0, fy - 1.0, fz), u)
    x01 = _lerp(g(0, 0, 1, fx, fy, fz - 1.0), g(1, 0, 1, fx - 1.0, fy, fz - 1.0), u)
    x11 = _lerp(g(0, 1, 1, fx, fy - 1.0, fz - 1.0),
                g(1, 1, 1, fx - 1.0, fy - 1.0, fz - 1.0), u)
    return _lerp(_lerp(x00, x10, v), _lerp(x01, x11, v), w)


def _lerp(a, b, t):
    return a + t * (b - a)


def fbm3(o, x, y, z):
    """Four octaves of `perlin3`, lacunarity 2, gain 1/2, mapped to [0, 1]
    (`texbake::fbm3`)."""
    s = 0.0
    amp = 1.0
    norm = 0.0
    f = 1.0
    for _ in range(4):
        s = s + amp * perlin3(o, x * f, y * f, z * f)
        norm += amp
        amp *= 0.5
        f *= 2.0
    return clamp01(o, 0.5 + FBM3_GAIN * (s / norm))


def voronoi_f1_3(o, x, y, z, randomness):
    """The distance to the nearest feature point of the unit lattice of ℝ³. The
    point of cell `c` is `c + 1/2 + randomness·(r − 1/2)` per axis, with `r`
    from `rand3` at salts 2, 3 and 4 (`texbake::voronoi_f1_3`)."""
    cx, cy, cz = o.as_int(o.floor(x)), o.as_int(o.floor(y)), o.as_int(o.floor(z))
    best = None
    if o.numpy:
        # the hash products of each axis, once per (salt, offset): the integers
        # of `rand3`, so the result is the same to the last bit.
        hx = {(sa, d): _mul32(o, o.u32(cx + d + sa * 7919), 374761393)
              for sa in (2, 3, 4) for d in (-1, 0, 1)}
        hy = {(sa, d): _mul32(o, o.u32(cy + d - sa * 104729), 668265263)
              for sa in (2, 3, 4) for d in (-1, 0, 1)}
        hz = {(sa, d): _mul32(o, o.u32(cz + d + sa * 15731), 2246822519)
              for sa in (2, 3, 4) for d in (-1, 0, 1)}
        fcx, fcy, fcz = cx.astype(float), cy.astype(float), cz.astype(float)
        for dz in (-1, 0, 1):
            for dy in (-1, 0, 1):
                for dx in (-1, 0, 1):
                    r = [_fin(o, hx[(sa, dx)] ^ hy[(sa, dy)] ^ hz[(sa, dz)]) / 4294967296.0
                         for sa in (2, 3, 4)]
                    px = (fcx + dx) + 0.5 + randomness * (r[0] - 0.5)
                    py = (fcy + dy) + 0.5 + randomness * (r[1] - 0.5)
                    pz = (fcz + dz) + 0.5 + randomness * (r[2] - 0.5)
                    d = (px - x) * (px - x) + (py - y) * (py - y) + (pz - z) * (pz - z)
                    best = d if best is None else o.minimum(best, d)
        return o.sqrt(best)
    for dz in (-1, 0, 1):
        for dy in (-1, 0, 1):
            for dx in (-1, 0, 1):
                gx, gy, gz = cx + dx, cy + dy, cz + dz
                px = gx + 0.5 + randomness * (rand3(o, gx, gy, gz, 2) - 0.5)
                py = gy + 0.5 + randomness * (rand3(o, gx, gy, gz, 3) - 0.5)
                pz = gz + 0.5 + randomness * (rand3(o, gx, gy, gz, 4) - 0.5)
                d = (px - x) * (px - x) + (py - y) * (py - y) + (pz - z) * (pz - z)
                best = d if best is None else o.minimum(best, d)
    return o.sqrt(best)


def band(o, t):
    """The periodic band profile of `wave`, in [0, 1], one period per unit of
    `t`: 1/2 at `t = 0`, 1 at `t = 1/4`, 0 at `t = 3/4`. It is the smoothstep of
    a triangle wave, so it has a zero slope at each crest and trough, and no
    `sin` (`texbake::band`)."""
    q = t + 0.25
    q = q - o.floor(q)
    tri = 1.0 - _abs(o, 2.0 * q - 1.0)
    return tri * tri * (3.0 - 2.0 * tri)


def _abs(o, x):
    return o.maximum(x, -x)


def solid_coord(o, spec, p, lo, span):
    """The kernel coordinate `q` of a SOLID leaf at the texture-space point `p`
    (`texbake::solid_coord`).

    The default frame has normal +X and up +Z in object space: its local axes
    are x = Y, y = Z and z = X (local z is the normal, local y the up, local
    x = y × z). A leaf with a `frame:` reads the axes of that frame (`framed_coord`).
    A `pitch: d` leaf reads metres, `q = local(p) / d` (here as
    `local(p) · (1 / d)`, the spec's `scale`). A `scale: s` leaf reads the
    part's bounding box mapped to [0, 1] per axis, `q = s · local(g)` with
    `g = (p − lo) / span`, and 1/2 on an axis whose span is 0."""
    s = spec["scale"]
    if spec.get("frame") or spec.get("stretch", 1.0) != 1.0:
        return framed_coord(o, spec, p, lo, span)
    if spec.get("metric"):
        g = p
    elif o.numpy:
        np = o.np
        g = []
        for k in range(3):
            sp = np.asarray(span[k], dtype=float)
            flat = sp <= 1e-12
            g.append(np.where(flat, 0.5, (p[k] - lo[k]) / np.where(flat, 1.0, sp)))
    else:
        g = [((p[k] - lo[k]) / span[k]) if span[k] > 1e-12 else 0.5 for k in range(3)]
    return [g[1] * s, g[2] * s, g[0] * s]


# The frame of a leaf that states none: `(origin, normal, up)`.
DEFAULT_FRAME = ((0.0, 0.0, 0.0), (1.0, 0.0, 0.0), (0.0, 0.0, 1.0))


def rates(spec):
    """`texbake::TexSpec::rates`: how fast the solid reading of a leaf changes along each
    axis of the texture space; 0 is an axis with no pattern."""
    _, z, y = spec.get("frame") or DEFAULT_FRAME
    x = (y[1] * z[2] - y[2] * z[1], y[2] * z[0] - y[0] * z[2], y[0] * z[1] - y[1] * z[0])
    long = 1.0 / spec.get("stretch", 1.0)
    own = {"wave": (0.0, 0.0, long), "rings": (1.0, 1.0, 0.0)}.get(spec["kind"], (1.0, 1.0, long))
    out = [math.sqrt(sum((own[i] * a[k]) ** 2 for i, a in enumerate((x, y, z)))) for k in range(3)]
    return [r if r > 1e-6 else 0.0 for r in out]       # the rounding of a right angle


def framed_coord(o, spec, p, lo, span):
    """`solid_coord` of a leaf with a `frame:` (`texbake::framed_coord`): the frame
    has the origin `c`, and the axes `a` = (y × z, y, z) with z its normal and y its
    up. A `pitch:` leaf reads `q_i = a_i · (p − c) · s`. A `scale:` leaf reads the
    box of the part as the axes see it: `a_i · p` mapped to [0, 1] over the eight
    corners of the box. So its origin has no effect. `stretch:` divides the coordinate
    along the normal."""
    s, (c, z, y) = spec["scale"], spec.get("frame") or DEFAULT_FRAME
    x = (y[1] * z[2] - y[2] * z[1], y[2] * z[0] - y[0] * z[2], y[0] * z[1] - y[1] * z[0])
    out = []
    for a in (x, y, z):
        if spec.get("metric"):
            t = a[0] * (p[0] - c[0]) + a[1] * (p[1] - c[1]) + a[2] * (p[2] - c[2])
        else:
            t = a[0] * (p[0] - lo[0]) + a[1] * (p[1] - lo[1]) + a[2] * (p[2] - lo[2])
            e0, e1, e2 = a[0] * span[0], a[1] * span[1], a[2] * span[2]
            low = o.minimum(e0, 0.0) + o.minimum(e1, 0.0) + o.minimum(e2, 0.0)
            wide = _abs(o, e0) + _abs(o, e1) + _abs(o, e2)
            flat = wide <= 1e-12
            t = o.select(flat, 0.5, (t - low) / o.select(flat, 1.0, wide))
        out.append(t * s)
    out[2] = out[2] / spec.get("stretch", 1.0)
    return out


# A face lies ACROSS a lattice axis when its unit normal has this length along the axis, and
# the step from a face into the body, in cells (`texbake::ACROSS`, `texbake::INSIDE`).
ACROSS, INSIDE = 1.0 - 1e-6, 1e-3


def on_flat_face(o, spec, q, n):
    """The kernel coordinate `q` of a `checker`, a `grid` or a `dots` on a face with the
    outward unit normal `n` in texture space (`texbake::on_flat_face`, op-sem "A face
    across the cells").

    A flat face can lie across a lattice axis, at any height of a cell. It then reads the
    MIDDLE of the cell on its inner side: along that axis the cell has no line there, all
    its dots, and no border that the rounding decides. Another face keeps `q`. A zero `n`
    is a sample with no face."""
    if spec["kind"] not in ("checker", "grid", "dots", "missing_texture"):
        return q
    _, z, y = spec.get("frame") or DEFAULT_FRAME
    x = (y[1] * z[2] - y[2] * z[1], y[2] * z[0] - y[0] * z[2], y[0] * z[1] - y[1] * z[0])
    out = []
    for v, a in zip(q, (x, y, z)):
        along = a[0] * n[0] + a[1] * n[1] + a[2] * n[2]
        step = o.select(along < 0.0, -INSIDE, INSIDE)
        mid = o.floor(v + LATTICE_OFFSET - step) + 0.5 - LATTICE_OFFSET
        out.append(o.select(_abs(o, along) < ACROSS, v, mid))
    return out


def saw(o, t):
    """The field of `rings` at `t` rings: 0 at the start of a ring, up to 1 at its end
    (`texbake::saw`)."""
    return t - o.floor(t)


def sample3(o, spec, q, phase=0.0):
    """The SOLID reading of a leaf at the kernel coordinate `q` (from
    `solid_coord`): linear RGB (`texbake::sample3`). `phase` moves the bands of a
    `wave` or of `rings`, 1 for one band."""
    base, accent = spec["base"], spec["accent"]
    k = spec["kind"]
    if k in ("checker", "grid", "dots", "voronoi", "noise", "missing_texture"):
        x, y, z = (q[0] + LATTICE_OFFSET, q[1] + LATTICE_OFFSET, q[2] + LATTICE_OFFSET)
    else:
        x, y, z = q
    if k in ("checker", "missing_texture"):
        even = o.mod(o.floor(x) + o.floor(y) + o.floor(z), 2) == 0
        c = _pick3(o, even, base, accent)
    elif k == "grid":
        m = 0.04
        fx, fy, fz = x - o.floor(x), y - o.floor(y), z - o.floor(z)
        line = o.any_of(fx < m, fx > 1 - m, fy < m, fy > 1 - m, fz < m, fz > 1 - m)
        c = _pick3(o, line, accent, base)
    elif k == "dots":
        d = voronoi_f1_3(o, x, y, z, 0.35)
        c = mix3(base, accent, 1.0 - smoothstep(o, 0.26, 0.34, d))
    elif k == "voronoi":
        d = clamp01(o, voronoi_f1_3(o, x, y, z, 1.0))
        c = mix3(base, accent, d)
    elif k == "wave":
        c = mix3(base, accent, band(o, z * WAVE_CYCLES + phase))
    elif k == "rings":
        f = saw(o, o.sqrt(x * x + y * y) + phase)
        c = mix3(base, accent, f) if spec["two_tone"] else [f, f, f]
    elif k == "noise":
        f = fbm3(o, x, y, z)
        c = mix3(base, accent, f) if spec["two_tone"] else [f, f, f]
    else:                                                     # gradient
        f = clamp01(o, z)
        c = mix3(base, accent, f) if spec["two_tone"] else [f, f, f]
    return _finish(o, spec, c, q[0])


# ============================================================= the leaf spec ==

# kind → (cells per tile, lattice period): `texbake::metric_tile`'s table.
# The length of one `wave` band at scale 1: `1 / WAVE_CYCLES`.
WAVE_SCALE = PI * PI / 10.0

METRIC_TILE = {"checker": (2.0, 0), "grid": (1.0, 0), "dots": (8.0, 8),
               "voronoi": (8.0, 8), "noise": (8.0, 8),
               "wave": (WAVE_SCALE, 0)}


def pitch_scale(pattern: str, pitch: float) -> float:
    """The `scale` of a `pitch:` leaf, so that the pattern repeats each `pitch` metres
    (`texbake::pitch_scale`). A `wave` of scale 1 has a band of `WAVE_SCALE` units (AF-293)."""
    return (WAVE_SCALE if pattern == "wave" else 1.0) / max(float(pitch), 1e-6)


def spec_of(tdef: dict, metric: bool = True) -> dict:
    """A `TextureDef` wire record reduced to what a kernel reads —
    `texbake::spec_from_def`. `metric=False` is `region_spec_from_def`: a
    `pitch:` leaf is one repeat each `pitch` over the region, with no seamless tile.
    The key `metric` is true for a `pitch:` leaf: its SOLID reading is metric.
    An image leaf gives the loud magenta marker (the caller filters out an image
    that loads)."""
    pitch = tdef.get("pitch")
    if pitch:
        scale = pitch_scale(tdef.get("pattern"), pitch)
    else:
        scale = max(float(tdef.get("scale") or 1.0), 1e-4)
    colors = [list(map(float, c)) for c in (tdef.get("colours") or []) if c]
    two_tone = len(colors) >= 2
    base, accent = (colors[0], colors[1]) if two_tone else ([0.75, 0.75, 0.75],
                                                            [0.18, 0.18, 0.18])
    rng = tdef.get("range")
    rng = (float(rng[0]), float(rng[1])) if rng and len(rng) >= 2 else None
    if tdef.get("image"):
        return {"kind": "missing_texture", "scale": 8.0, "base": [1.0, 0.0, 1.0],
                "accent": [0.03, 0.03, 0.03], "two_tone": True, "range": rng,
                "period": 0, "tile_m": None, "metric": False, "frame": None, "stretch": 1.0}
    pat = tdef.get("pattern") or "checker"
    if pat not in ("checker", "grid", "dots", "voronoi", "wave", "noise", "rings"):
        pat = "gradient"       # gradient, and any unrecognised word
    # R14: `range:` remaps the RAW field. With no `colours:` a stated range
    # replaces the five two-tone patterns' default grey ends, and the output
    # remap is not applied again — `texbake::spec_from_def`, same comment.
    if not two_tone and rng is not None and pat in ("checker", "grid", "dots",
                                                     "voronoi", "wave"):
        lo, hi = rng
        base, accent, rng = [lo, lo, lo], [hi, hi, hi], None
    period, tile_m = 0, None
    if pitch and metric and pat in METRIC_TILE:
        scale, period = METRIC_TILE[pat]
        # one band of a `wave` is one pitch
        tile_m = (1.0 if pat == "wave" else scale) * max(float(pitch), 1e-6)
    return {"kind": pat, "scale": scale, "base": base, "accent": accent,
            "two_tone": two_tone, "range": rng, "period": period, "tile_m": tile_m,
            "metric": bool(pitch), "frame": tdef.get("frame"),
            "stretch": float(tdef.get("stretch") or 1.0)}


# The largest whole cell count `for_chart` gives a kernel (`texbake::MAX_CHART_CELLS`).
MAX_CHART_CELLS = 1048576.0


def for_chart(spec: dict) -> dict:
    """The leaf as the 2-D reading draws it on a `uv:chart` TILE
    (`texbake::TexSpec::for_chart`).

    A tile holds the chart unit cell and the sampler repeats it, at the wrap of
    a cylinder wall and where the height runs past 1. A kernel with no period
    at the leaf scale shows a seam there, so this gives the kernel a period of
    the whole unit cell: noise, voronoi and dots take `n = max(1, floor(scale +
    1/2))` cells and wrap their lattice modulo `n`; wave takes a whole number of
    cycles. checker, grid, rings and gradient keep the author's count, and a `pitch:`
    leaf (`metric`) keeps its own metric period."""
    if spec.get("metric") or spec.get("period", 0) > 0:
        return spec
    out = dict(spec)
    k = spec["kind"]
    if k in ("noise", "voronoi", "dots"):
        n = min(max(math.floor(spec["scale"] + 0.5), 1.0), MAX_CHART_CELLS)
        out["scale"], out["period"] = float(n), int(n)
    elif k == "wave":
        c = min(max(math.floor(spec["scale"] * WAVE_CYCLES + 0.5), 1.0), MAX_CHART_CELLS)
        out["scale"] = c / WAVE_CYCLES
    return out


def chart_tree(node):
    """The tree with each procedural leaf as `for_chart` draws it
    (`texbake::TexNode::for_chart`)."""
    k = node[0]
    if k == "leaf":
        return ("leaf", for_chart(node[1]))
    if k in ("const", "image"):
        return node
    return (k,) + tuple(chart_tree(c) if isinstance(c, tuple) else c for c in node[1:])


# ============================================================== the strip ==
# A fine `wave` grain that an atlas cannot resolve is a function of ONE
# coordinate, so a strip of `STRIP_PX` texels holds it (`texbake`, "the 1-D
# STRIP"). The text is the Rust module's; these are the twins.

STRIP_PX = 128               # `texbake::STRIP_PX`
STRIP_SUBSAMPLES = 4         # `texbake::STRIP_SUBSAMPLES`


STRIP_MAX_PX = 4096          # `texbake::STRIP_MAX_PX`


def strip_scale(node):
    """The repeat count of a tree that a strip can hold, or None."""
    lay = strip_layout(node)
    return lay and lay[0]


def strip_layout(node):
    """`(repeat count, texels)` of the strip that holds the tree, or None
    (`texbake::TexNode::strip_layout`): every leaf is a `wave` with a `pitch:` in the
    default frame, there is no image leaf and no `phase`, and the waves have a common period with at most
    `STRIP_MAX_PX / 4` repeats of the finest one."""
    scales = []

    def walk(n):
        k = n[0]
        if k == "const":
            return True
        if k in ("image", "phase"):
            return False
        if k == "leaf":
            sp = n[1]
            if (sp["kind"] != "wave" or not sp.get("metric") or sp.get("frame")
                    or sp.get("stretch", 1.0) != 1.0):
                return False
            scales.append(sp["scale"])
            return True
        return all(walk(c) for c in n[1:] if isinstance(c, tuple))

    if not walk(node) or not scales:
        return None
    low, high = min(scales), max(scales)
    for k in range(1, STRIP_MAX_PX // 4 + 1):
        base = low / k
        repeats = high / base
        if repeats * 4.0 > STRIP_MAX_PX:
            return None
        if all(abs(s / base - round(s / base)) < 1e-6 for s in scales):
            r = round(repeats)
            px = STRIP_PX if r == 1 else 1 << (r * 8 - 1).bit_length()
            return base, min(max(px, STRIP_PX), STRIP_MAX_PX)
    return None


def strip_period_m(scale):
    """The length in metres of one strip period (`texbake::strip_period_m`)."""
    return 1.0 / (scale * WAVE_CYCLES)


def strip_dir(n):
    """The direction in a face, perpendicular to `X`, that the strip's V runs
    along: `n × X` normalized, or `Y` for a face whose normal is `±X`
    (`texbake::strip_dir`)."""
    cy, cz = n[2], -n[1]
    ln = math.sqrt(cy * cy + cz * cz)
    nn = math.sqrt(n[0] * n[0] + n[1] * n[1] + n[2] * n[2])
    if ln > 1e-9 * max(nn, 1e-300):
        return (0.0, cy / ln, cz / ln)
    return (0.0, 1.0, 0.0)


def strip_uv(p, d, scale):
    """The strip coordinate `(u, v)` of a texture-space point `p` on a face with
    the V direction `d` (`texbake::strip_uv`)."""
    k = scale * WAVE_CYCLES
    return (p[0] * k, (p[0] * d[0] + p[1] * d[1] + p[2] * d[2]) * k)


def luminance(c):
    """The Rec. 709 luminance of a linear triple (`texbake::luminance`)."""
    return 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]


# ============================================================== the tree ==
# A tree node is a tuple, as `texture_equiv.build_tree` builds it:
#   ("const", rgb) | ("leaf", spec) | ("image", grid, filter)
#   ("mix", a, b, m) | ("mul" | "add" | "sub", a, b)
#   ("smoothstep" | "clamp" | "remap", t, lo, hi)
# An image `grid` has `sample_with(o, filter, x, y)`: column x·W, row y·H from the
# top of the file.

class Sample:
    """The views of one surface sample (plan §4) that a tree reads.

    `uv`     the image coordinate: column `uv[0]·W`, row `uv[1]·H` from the top.
    `puv`    the 2-D reading's coordinate of a procedural leaf.
    `solid`  `(p, lo, span, n)` for the SOLID reading of a procedural leaf (the
             texture-space point, the part's texture-space bounding box, and the
             outward unit normal of the face there, zero for no face), or None for
             the 2-D reading.
    `mark`   the sample is on a mark: a leaf with no `frame:` reads `puv`."""

    __slots__ = ("uv", "puv", "solid", "mark")

    def __init__(self, uv, puv, solid=None, mark=False):
        self.uv, self.puv, self.solid, self.mark = uv, puv, solid, mark


def sample_at(o, node, s: Sample):
    """The value of the tree `node` at the sample `s`: linear RGB
    (`texbake::sample_node_at`)."""
    k = node[0]
    if k == "const":
        c = node[1]
        like = s.uv[0]
        return [o.full(like, c[0]), o.full(like, c[1]), o.full(like, c[2])] if o.numpy \
            else list(c)
    if k in ("leaf", "phase"):
        by = 0.0
        if k == "phase":
            by, node = luminance(sample_at(o, node[2], s)), node[1]
        if s.solid is not None and (not s.mark or node[1].get("frame") is not None):
            p, lo, span, n = s.solid
            q = solid_coord(o, node[1], p, lo, span)
            return sample3(o, node[1], on_flat_face(o, node[1], q, n), by)
        return sample2(o, node[1], s.puv[0], s.puv[1], by)
    if k == "image":
        return node[1].sample_with(o, node[2], s.uv[0], s.uv[1])
    if k in ("smoothstep", "clamp", "remap"):
        c, lo, hi = sample_at(o, node[1], s), node[2], node[3]
        if k == "remap":
            return [lo + (hi - lo) * c[0], lo + (hi - lo) * c[1], lo + (hi - lo) * c[2]]
        v = luminance(c)
        if k == "clamp":
            r = o.minimum(o.maximum(v, lo), hi)
            return [r, r, r]
        u = o.minimum(o.maximum((v - lo) / (hi - lo), 0.0), 1.0)
        r = u * u * (3.0 - 2.0 * u)
        return [r, r, r]
    a, b = sample_at(o, node[1], s), sample_at(o, node[2], s)
    if k == "mul":
        return [a[0] * b[0], a[1] * b[1], a[2] * b[2]]
    if k == "add":
        return [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
    if k == "sub":
        return [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
    return mix3(a, b, luminance(sample_at(o, node[3], s)))


def reads(node, solid: bool) -> frozenset:
    """The inputs of a sample that the value depends on, `"chart"` and `"space"`: the union
    over the leaves (`TexNode::reads`). `solid` selects the reading of a procedural leaf."""
    k = node[0]
    if k == "leaf":
        return frozenset(["space" if solid else "chart"])
    if k == "image":
        return frozenset(["chart"])
    return frozenset().union(*(reads(c, solid) for c in node[1:] if isinstance(c, tuple)))


def _nodes(n):
    yield n
    for c in n[1:]:
        if isinstance(c, tuple):
            yield from _nodes(c)


def folded(n):
    """The tree without the parts that a constant removes: `0 · t` is 0, `1 · t` and `t ± 0` are
    `t`, a `mix` by the constant 0 is its first end, and an operation on constants is a constant
    (`texbake::TexNode::folded`). No sample changes, and a pattern that no sample can show
    costs no raster (AF-362)."""
    if n[0] in ("const", "leaf", "image"):
        return n

    def const(x, v):
        return x[0] == "const" and list(x[1]) == [v] * 3
    n = tuple(folded(x) if isinstance(x, tuple) else x for x in n)
    op, a, b = n[0], n[1], n[2]
    if op == "mix" and const(n[3], 0.0):
        return a
    if op == "mul":
        if const(a, 0.0) or const(b, 0.0):
            return ("const", [0.0] * 3)
        if const(a, 1.0) or const(b, 1.0):
            return b if const(a, 1.0) else a
    if op == "add" and (const(a, 0.0) or const(b, 0.0)):
        return b if const(a, 0.0) else a
    if op in ("sub", "phase") and const(b, 0.0):
        return a
    if any(x[0] in ("leaf", "image") for x in _nodes(n)):
        return n
    s = Sample((0.0, 0.0), (0.0, 0.0))
    return ("const", [float(c) for c in sample_at(SCALAR, n, s)])
