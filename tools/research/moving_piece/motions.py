"""Four motions, each with a superfrustum and with what the language has today. `of(t)`
gives the chart of the piece at the part t of the loop, and `line(t)` its centre line."""
import numpy as np
from pieces import bend_line, ellipsoid, loft, rounded, superfrustum

TAU = 2 * np.pi


def wave(t):
    return 0.5 * (1 - np.cos(TAU * t))


def section(p, s):
    """The section of a superfrustum at the part s of its height, as a section of a loft: the
    numbers that an author of a loft must compute."""
    H, end = p["height"], 1 if s < 0.5 else p.get("taper", 1)
    R = min(p.get("roundness", 1) * min(p["width"], p["depth"]) / 2 * end, 0.499 * H)
    m = 1 + (p.get("taper", 1) - 1) * s + 4 * p.get("bulge", 0) * s * (1 - s)
    e = min(s, 1 - s) * H
    inset = R - np.sqrt(max(0, R * R - max(0, R - e) ** 2))
    a, b = p["width"] / 2 * m - inset, p["depth"] / 2 * m - inset
    r = np.clip(p.get("roundness", 1) * min(p["width"], p["depth"]) / 2 * m - inset, 0, min(a, b))

    def at(f):
        x, y = rounded(np.full(len(f), a), np.full(len(f), b), np.full(len(f), r), f)
        return bend_line(x, y, np.full(len(f), s * H), H, p.get("bend", 0))
    return at


def lofted(numbers, n):
    """A loft through n sections of the same form. They are closer together at the ends: even
    sections leave lumps there, and the loft is then 2 to 6 times farther from the form."""
    at = 0.003 + 0.994 * 0.5 * (1 - np.cos(np.pi * np.linspace(0, 1, n)))
    return lambda f, g, t: loft(f, g, [section(numbers(t), s) for s in at])


def muscle(t):                       # an elbow closes from 0 to 130 degrees; the volume stays
    g = 1 + 0.35 * np.sin(np.radians(130) * wave(t) / 2) ** 2
    return dict(width=0.058, depth=0.056 * g, height=0.21 / g, taper=0.72, bulge=0.22, bend=0.5 * (g - 1), roundness=1.0)


def squash(t):                       # a body that lands and jumps; the volume stays
    k = 1 + 0.42 * np.sin(TAU * t)
    return dict(width=0.14 / k ** 0.5, depth=0.14 / k ** 0.5, height=0.2 * k, taper=0.8, bulge=0.25 * max(0, 1 - k), roundness=0.7)


def gill(t):                         # a cover that uncurls while it turns out at its hinge
    return dict(width=0.016, depth=0.12, height=0.16, taper=0.7, bend=1.7 - 1.3 * wave(t), roundness=0.8)


def tentacle(t):
    return dict(width=0.07, depth=0.07, height=0.5, taper=0.25, bend=1.3 + 1.9 * np.sin(TAU * t), roundness=1.0)


def sf(numbers):
    return lambda f, g, t: superfrustum(f, g, **numbers(t))


def ball(numbers):
    def at(f, g, t):
        p = numbers(t)
        k = 1 + p.get("bulge", 0) * 0.6
        return ellipsoid(f, g, p["width"] * k, p["depth"] * k, p["height"])
    return at


def turned(at, a):
    """The piece turned at its base about the y axis."""
    def go(f, g, t):
        c, s = np.cos(a(t)), np.sin(a(t))
        return at(f, g, t) @ np.array([[c, 0, -s], [0, 1, 0], [s, 0, c]])
    return go


def swing(t):
    return -0.75 * wave(t)


# name: (numbers, {contender: chart}, the turn at the base, does it bend)
MOTIONS = {
    "muscle": (muscle, dict(superfrustum=sf(muscle), loft=lofted(muscle, 7), ellipsoid=ball(muscle)), None, False),
    "squash": (squash, dict(superfrustum=sf(squash), loft=lofted(squash, 7), ellipsoid=ball(squash)), None, False),
    "gill": (gill, dict(superfrustum=turned(sf(gill), swing), loft=turned(lofted(gill, 7), swing),
                        ellipsoid=turned(ball(gill), swing)), swing, True),
    "tentacle": (tentacle, dict(superfrustum=sf(tentacle), loft=lofted(tentacle, 7)), None, True)}
