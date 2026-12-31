"""Instance-context records — the OPT-IN debug overlay behind AF-14.

A distribution (`map count:n`, `place (ring …)`, `linear`, `grid`, `chain`,
`mirror`) stamps one authored body many times. The canonical IR names the
result — `heliostat_field::0__1__reflector` is a real part id — but it does not
say WHY that copy is where it is. An author who selects one generated mirror
wants three facts: the values the distribution bound to the closure binders, the
placement frame the distribution generated for that copy, and the arguments the
copy passed into the sub-shape.

This module collects those three facts while the evaluator stamps. It is
compiler-internal scratch state, like `_AssemblyGraph`: the SUPPORTED surface is
`aitna.ir.compile_ir(..., instance_records=True)`, which turns the raw records
below into `aitna.ir.InstanceRecord` values. Nothing collects unless a caller
opens `collect()`, so the default compile pays nothing and emits nothing.

THE PATH LAW. One record is addressed by `path`, the string prefix that every
part of that copy carries. The path is a list of segments: a part statement
contributes its name, a distribution copy contributes its ordinal. The join law
below reproduces the evaluator's own naming — a part segment ends in `::`
(`_finalize_assembly_graph`), an ordinal joins with `__` (`_namespace_rig`) — so
`heliostat_field::0__1` is the path of the copy whose parts are
`heliostat_field::0__1__foundation` and the rest. Nesting composes by
construction: the inner `place` runs inside the outer `map` copy's scope, so its
records extend that copy's path.

A shape body is evaluated more than once per build (`eval_shape`, `eval_rig`,
`eval_materials`, `eval_anchors` each re-enter it). Records are therefore keyed
by path and the FIRST sighting wins. Two sightings of one path describe the same
copy, so this is de-duplication, not a choice.
"""
from __future__ import annotations

import contextlib
from typing import Any, Dict, List, Optional, Tuple

__all__ = ["collect", "active", "join_path", "part_scope", "copy_scope",
           "note_call", "set_placement"]


class Collector:
    """One build's records, in first-sighting order, keyed by path."""

    def __init__(self) -> None:
        self.segments: List[Tuple[str, Any]] = []
        self.records: Dict[str, dict] = {}
        # part path prefix (join_path at part_scope open) -> the part's seat
        # host, body-local (`relation_resolution.seat_host_map`). `copy_scope`
        # qualifies it into the record's `host` field.
        self.hosts: Dict[str, Optional[str]] = {}
        # the count of the copies and calls seen, so that `Env` knows which `let` holds one
        self.seen = 0


_ACTIVE: List[Collector] = []


def active() -> Optional[Collector]:
    """The open collector, or None when no caller asked for records."""
    return _ACTIVE[-1] if _ACTIVE else None


@contextlib.contextmanager
def collect():
    """Open a collector for the duration of one build."""
    c = Collector()
    _ACTIVE.append(c)
    try:
        yield c
    finally:
        _ACTIVE.pop()


@contextlib.contextmanager
def suspended():
    """Evaluate an expression that builds NO part. A `finish (faces from w)`
    evaluates `w` to name its faces. A distribution inside `w` then runs a second
    time, outside each part, and its copies are not copies of the model."""
    _ACTIVE.append(None)
    try:
        yield
    finally:
        _ACTIVE.pop()


def join_path(segments) -> str:
    """The segment list as the part-name prefix the evaluator gives this copy.

    A part segment appends `<name>::`; an ordinal appends `<idx>`. Both take a
    `__` separator, except directly after a part segment's `::`."""
    out = ""
    for kind, val in segments:
        sep = "__" if (out and not out.endswith("::")) else ""
        if kind == "part":
            out = f"{out}{sep}{val}::"
        else:
            out = f"{out}{sep}{val}"
    return out


@contextlib.contextmanager
def part_scope(name: str, host: Optional[str] = None):
    """Evaluate one `part` statement under `name`.

    A part statement is the ROOT of its own path inside the shape instance that
    declares it. So the scope keeps the segments up to the innermost open copy
    and drops any trailing part segment: `part b = … a …` resolves `a` while `b`
    is open, and `a`'s copies are `a::0`, never `b::a::0`.

    `host` is the part's seat host in its OWN body (the caller resolves it with
    `relation_resolution.seat_host_map`). The collector files it under the part
    path so `copy_scope` can stamp the qualified id on each record."""
    c = active()
    if c is None:
        yield
        return
    keep = len(c.segments)
    while keep and c.segments[keep - 1][0] == "part":
        keep -= 1
    saved = c.segments
    c.segments = saved[:keep] + [("part", name)]
    if host is not None:
        c.hosts.setdefault(join_path(c.segments), host)
    try:
        yield
    finally:
        c.segments = saved


def _qualified_host(c: Collector) -> Optional[str]:
    """The innermost part segment's seat host, as a graph-local part id.

    The host name is body-local, so its full id takes the prefix of the
    enclosing copy path: segments before the innermost part segment, joined by
    the path law. Returns None when no part segment is open or the part
    recorded no host."""
    k = None
    for i, (kind, _val) in enumerate(c.segments):
        if kind == "part":
            k = i
    if k is None:
        return None
    host = c.hosts.get(join_path(c.segments[:k + 1]))
    if host is None:
        return None
    return join_path(c.segments[:k] + [("part", host)]).rstrip(":")


@contextlib.contextmanager
def copy_scope(ordinal: int, provider: dict):
    """Evaluate copy `ordinal` of a distribution. `provider` carries the fields
    the distribution knows before the body runs (head, span, binders, frame).
    Yields the record dict, or None when no collector is open."""
    c = active()
    if c is None:
        yield None
        return
    c.seen += 1
    c.segments.append(("ordinal", int(ordinal)))
    path = join_path(c.segments)
    rec = c.records.get(path)
    if rec is None:
        rec = dict(provider)
        rec["path"] = path
        rec["parent_path"] = join_path(c.segments[:-1]).rstrip(":") or None
        rec["ordinal"] = int(ordinal)
        rec["host"] = _qualified_host(c)
        rec["call"] = None
        rec["placement"] = None
        c.records[path] = rec
    try:
        yield rec
    finally:
        c.segments.pop()


def note_call(callee: str, alias: Optional[str], span, source_path, args) -> None:
    """Record the sub-shape call the innermost open copy instances. A call
    outside every distribution records nothing — the IR already names it."""
    c = active()
    if c is None:
        return
    c.seen += 1
    if not c.segments or c.segments[-1][0] != "ordinal":
        return
    rec = c.records.get(join_path(c.segments))
    if rec is None or rec.get("call") is not None:
        return
    rec["call"] = {"callee": callee, "alias": alias, "span": span,
                   "source_path": source_path, "args": list(args)}


def set_placement(rec: Optional[dict], placement) -> None:
    """The pose the distribution applied to this copy (identity when the closure
    placed itself from its `Frame` binder)."""
    if rec is not None and rec.get("placement") is None:
        rec["placement"] = placement
