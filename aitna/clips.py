"""The clips of a program: `clip NAME = { animate … }` (operational semantics §9.3.1).

A channel is `(name, meta)`, as in `render.resolve_channels`. The `meta` of a line in a clip has
`clip`, the PATH of the clip: the instances from the root and its name. The Rust twin is
`rust/aitna-core/src/anim.rs` (`ClipOf`, `sets_of`, `shows`), and it has the reasons."""
from . import rigmath, vocab


def plays_once(meta):
    """Does the channel play one time? The default mode is that of `rigmath.sweep_value`."""
    mode = meta.get("mode")
    if mode:
        return mode == "once"
    return meta.get("kind") != "angle" and not isinstance(meta.get("domain"), tuple)


def one_clip_for_each_name(paths):
    """The text of the refusal when two clips get one name in the file, or None. The copies of
    one layout share the path of a clip, and they play together."""
    seen = {}
    for path in paths:
        name = "__".join(path)
        if seen.setdefault(name, path) != path:
            return vocab.clip_twice(name, seen[name], path)
    return None


def one_home_for_each_clock(clocks):
    """The text of the refusal when a clip of each of two instances moves one clock, or None.
    `clocks` are `(name of the clock, path of the clip)`. All instances of a shape share the clock
    of a param, so a player cannot run the clip of one of them alone."""
    seen = {}
    for name, path in clocks:
        if seen.setdefault(name, path)[:-1] != path[:-1]:
            return vocab.clip_of_two(name, seen[name], path)
    return None


def key(chan):
    """What tells two channels apart: one param can have a line in each of two clips."""
    return chan[0], chan[1].get("clip")


def _step_at(line, s):
    """The value of a line of a step at its second `s`. From its end on, the value there: a line
    that repeats and has just run a whole cycle holds the end of that cycle."""
    phase = min(max(s, 0.0), line["secs"]) / line["period"]
    whole = abs(phase - round(phase)) < 1e-9
    if line["mode"] == "loop" and whole and s >= line["secs"] - 1e-9:
        return rigmath.sweep_value({**line, "mode": "once"}, 1.0)
    return rigmath.sweep_value(line, float(round(phase)) if whole else phase)


def lower_sequence(name, steps):
    """The lines of the `sequence` `name`, one for each joint or param that its clips move
    (operational semantics §9.3.3). Each is an ordinary `once` line, whose `ease` runs the steps, so each
    reader of a line reads it as any other one. `steps` is `[(clip or None, lines)]`, and a line is an entry
    of `evaluator.shape_animations` with its range and its mode stated. Rust twin: `anim.rs::lower_sequence`."""
    rows, total = {}, 0.0
    for clip, lines in steps:
        once = [m.get("period") or rigmath.DEFAULT_PERIOD for m in lines if m["mode"] == "once"]
        if not once:
            continue                            # the checker refuses it
        secs = max(once)
        for m in lines:
            rows.setdefault(m["name"], []).append(
                {**m, "start": total, "secs": secs, "clip": clip, "period": m.get("period") or rigmath.DEFAULT_PERIOD})
        total += secs

    def row(channel, own):
        ends = [v for m in own for v in m["domain"]]
        lo, hi = min(ends), max(ends)

        def ease(u):
            t = u * total
            m = next((m for m in reversed(own) if m["start"] <= t + 1e-9), own[0])
            return (_step_at(m, t - m["start"]) - lo) / (hi - lo) if hi > lo else 0.0
        return {"name": channel, "mode": "once", "domain": (lo, hi), "period": total, "ease": ease,
                "clip": (name,), "steps": own}
    return [row(c, own) for c, own in rows.items()]


def _periods(metas):
    return rigmath.loop_timebase([m["period"] for m in metas if m.get("period")])


def _time(metas):
    """`(t, once)` of the lines of one clip. One `once` line makes the clip play one time. It
    ends with its longest `once` line, and a line that repeats runs until then."""
    if any(plays_once(m) for m in metas):    # there a line with no period has its own
        for m in metas:
            m["period"] = m.get("period") or rigmath.DEFAULT_PERIOD
    ends = [m["period"] for m in metas if plays_once(m)]
    return (max(ends), True) if ends else (_periods(metas), False)


def clip_sets(chans):
    """`[(name, named, channels, t, once)]`: each clip of the program in its order, and then
    `loop` and `once` of the lines outside."""
    named, out = {}, []
    for c in chans:
        if c[1].get("clip"):
            named.setdefault("__".join(c[1]["clip"]), []).append(c)
    for name, cs in named.items():
        out.append((name, True, cs, *_time([c[1] for c in cs])))
    rest = [c for c in chans if not c[1].get("clip")]
    loop, once = [c for c in rest if not plays_once(c[1])], [c for c in rest if plays_once(c[1])]
    if loop:
        out.append(("loop", False, loop, _periods([c[1] for c in loop]), False))
    if once:
        ends = [c[1]["period"] for c in once if c[1].get("period")]
        out.append(("once", False, once, max(ends, default=None), True))
    return out


def view(chans, requested=None):
    """The channels of a picture that plays one thing: the clip `requested`, or else the first
    clip, with the `loop` lines outside. A program with no clip gives all its channels."""
    sets = clip_sets(chans)
    names = [s[0] for s in sets if s[1]]
    if not names:
        return chans
    first = requested if requested in names else names[0]
    return [c for name, named, cs, *_ in sets if name == first and named or name == "loop" and not named
            for c in cs]


def cycles(meta, t, once):
    """The cycles of a line in a clip of `t` seconds. A clip that repeats has a whole number."""
    p = meta.get("period")
    if not (t and p):
        return 1
    return t / p if once else max(1, round(t / p))


def steps_of(lines):
    """The steps of a show that move something: 1 for a clip. `lines` are those of `shows`."""
    return max(1, len({s["start"] for line in lines for s in line[1].get("steps", ())}))


def shows(chans):
    """What a player runs at the same time, `[(clip, ends, lines)]`, and a line is
    `(name, meta, value at the share u, whole cycles)`: each clip, one after the other, with the
    `loop` lines outside the clips under it. A program with no clip has one show."""
    def line(c, cyc, runs, once):
        def at(u):
            x = u * runs
            return rigmath.sweep_value(c[1], (min(x, 1.0) if once else x) * cyc)
        return c[0], c[1], at, -int(-(cyc * (min(runs, 1.0) if once else runs)) // 1)
    if not any(c[1].get("clip") for c in chans):
        t = _periods([c[1] for c in chans])
        return [(None, False, [line(c, cycles(c[1], t, False), 1.0, False) for c in chans])]
    sets = clip_sets(chans)
    low = next((s for s in sets if s[0] == "loop" and not s[1]), None)
    top = [s for s in sets if s is not low] or [low]
    out = []
    for s in top:
        span = whole = rigmath.clip_duration(s[3])
        under = low if s is not low else None
        if under:
            other = rigmath.clip_duration(under[3])
            whole = max(span, other) if s[4] else rigmath.loop_timebase([span, other])
        lines = []
        for _, _, cs, t, once in [s] + ([under] if under else []):
            runs = whole / rigmath.clip_duration(t)
            lines += [line(c, cycles(c[1], t, once), runs, once) for c in cs]
        out.append((s[0] if s[1] else None, s[4], lines))
    return out
