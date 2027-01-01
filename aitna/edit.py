"""aitna/edit.py — structured source-mutation ops (the insertion seam).

`rewrite.py` edits EXISTING literal spans; this module INSERTS and RESHAPES whole
statements. It is the seam the IDE visual-modeling work (private, not tracked in
this repo) calls `insert_statement` /
`extract_to_let`, and the write path the face-paint tool's `add_finish` and its
isolable-if-named NAMING PATH ride on.

Two load-bearing properties, both inherited from the plan:

  * **Surgical splices, never a full reprint.** Only the inserted/replaced text is
    freshly written; every untouched byte survives verbatim, so a human's
    formatting and comments live through a tool edit (and vice-versa). Spans come
    from the real parser (`Node.end_*`), never a regex or a brace scan.
  * **Checker gate or refuse.** After every op the produced source must re-parse
    and introduce NO new hard error, or the op raises — it never returns broken
    source. The gate is DIFF-based (a pre-existing unrelated error in the buffer
    does not block an otherwise-valid edit).

Pure Python (parse + check only, no Blender), so the seam is unit-testable
without a realize. Callers that need geometry (the synthesizer) live in
`aitna/bpy/synth.py` and import this.
"""
from __future__ import annotations

import re
from collections import Counter

from . import ast as A
from .rewrite import _parse, _offset_at, _span_contains, _walk, bound_inside
from .checker import check_text

_IDENT = re.compile(r"^[A-Za-z_][A-Za-z0-9_]*$")


# --------------------------------------------------------------------------- #
#  shape / statement location                                                  #
# --------------------------------------------------------------------------- #
def _find_shape(nodes, shape):
    """The named ShapeDef, or the LAST shape when `shape` is None (append-target
    default). Raises when the name is given but absent, or there is no shape."""
    shapes = [n for n in nodes if isinstance(n, A.ShapeDef)]
    if not shapes:
        raise ValueError("no shape to edit")
    if shape is None:
        return shapes[-1]
    for sd in shapes:
        if sd.name == shape:
            return sd
    raise ValueError(f"shape {shape!r} not found")


def _brace_off(source, sd):
    """Byte offset of the shape body's closing `}`."""
    after = _offset_at(source, sd.end_line, sd.end_col)   # just past the '}'
    i = min(after, len(source)) - 1
    while i >= 0 and source[i] != "}":
        i -= 1
    if i < 0:
        raise ValueError("shape has no closing brace span")
    return i


def _body_indent(source, sd):
    """The body's leading-whitespace convention: the indent of the first body
    statement that opens its own line, else two spaces."""
    for st in sd.body:
        if st.line != sd.line and not getattr(st, "clip", ""):
            off = _offset_at(source, st.line, st.col)
            bol = source.rfind("\n", 0, off) + 1
            lead = source[bol:off]
            if lead.strip() == "":
                return lead
    return "  "


# Statement SECTIONS. Files are conventionally grouped — geometry, finishes, and
# animation each in a run — and while order is semantically inert (the checker
# pre-binds names), a fresh statement should land with its own kind: a `finish`
# among the finishes, a `joint`/`animate` among the animation. We GROUP by kind
# (insert after the last same-section statement) rather than impose a canonical
# order, since assets differ on where the finish run sits relative to animation.
_NODE_SECTION = {"FinishStmt": "finish", "JointStmt": "anim", "AnimateStmt": "anim", "SequenceStmt": "anim", "RangesetStmt": "anim"}
_KW_SECTION = {"finish": "finish", "joint": "anim", "animate": "anim"}


def _section_of_node(st):
    return _NODE_SECTION.get(type(st).__name__, "geo")


def _section_of_text(stmt_text):
    """The section a raw statement string belongs to, by its leading keyword."""
    head = stmt_text.lstrip()
    kw = head.split(None, 1)[0] if head else ""
    return _KW_SECTION.get(kw, "geo")


def _owning_stmt(sd, span):
    """The body statement of `sd` whose source span contains the span's start —
    the anchor a hoisted `let` is inserted just before."""
    line, col = int(span[0]), int(span[1])
    hit = None
    for st in sd.body:
        if _span_contains(st, line, col):
            if hit is None or (st.line, st.col) >= (hit.line, hit.col):
                hit = st
    return hit


def _stmt_at(nodes, line, col):
    """The innermost statement (shape body member, else top-level) at (line, col)."""
    hit = None

    def consider(st):
        nonlocal hit
        if _span_contains(st, line, col) and (
                hit is None or (st.line, st.col) >= (hit.line, hit.col)):
            hit = st

    for n in nodes:
        if isinstance(n, A.ShapeDef):
            for st in n.body:
                consider(st)
        consider(n)
    return hit


def _bound_names(nodes, sd):
    """Every name already bound at the file top level or in `sd`'s body — the
    collision set a freshly hoisted `let` must avoid."""
    out = set()
    for n in nodes:
        nm = getattr(n, "name", None)
        if nm:
            out.add(nm)
    for st in sd.body:
        nm = getattr(st, "name", None)
        if nm:
            out.add(nm)
    return out


# --------------------------------------------------------------------------- #
#  splice + checker gate                                                        #
# --------------------------------------------------------------------------- #
def _apply(source, edits):
    """Apply (start, end, text) byte edits computed against `source`. Insertions
    (start == end) are allowed. Applied end-first so earlier offsets stay valid;
    overlapping replacements are an error."""
    edits = sorted(edits, key=lambda e: (e[0], e[1]), reverse=True)
    for hi, lo in zip(edits, edits[1:]):
        if lo[1] > hi[0]:                          # lower edit's end past higher's start
            raise ValueError("overlapping edits")
    out = source
    for s, e, t in edits:
        out = out[:s] + t + out[e:]
    return out


def _gate(original, edited, base_dir, what):
    """Return `edited` iff it still parses and introduces no NEW hard error vs
    `original` (diff-based, so a pre-existing unrelated error does not block).
    Otherwise raise — the op refuses rather than emit broken source."""
    res = check_text(edited, base_dir=base_dir)
    if not res.parsed:
        d = res.diagnostics[0] if res.diagnostics else None
        raise ValueError(f"{what} produced source that no longer parses"
                         + (f": {d.msg}" if d else ""))
    before = Counter(d.code for d in check_text(original, base_dir=base_dir).errors)
    after = Counter(d.code for d in res.errors)
    new = {c for c in after if after[c] > before.get(c, 0)}
    if new:
        d = next(d for d in res.errors if d.code in new)
        raise ValueError(f"{what} rejected by checker: {d.code} {d.msg}")
    return edited


# --------------------------------------------------------------------------- #
#  public ops                                                                   #
# --------------------------------------------------------------------------- #
def insert_statement(source, stmt_text, shape=None, base_dir=None):
    """Insert `stmt_text` as a new statement at the END of a shape body (before
    its closing `}`), matching the body's indent. `shape` names the target (last
    shape when None). Returns (new_source, {"line": <1-based inserted line>}).
    Raises if the result fails the checker gate.

    Statement order is not a binding constraint (the checker pre-binds names), so
    placement is house-style, not a correctness requirement. The new statement is
    grouped with its own SECTION — after the last existing `finish` (resp.
    joint/animate) — falling back to end-of-body when that section is empty."""
    nodes = _parse(source)
    sd = _find_shape(nodes, shape)
    indent = _body_indent(source, sd)

    # group with the last same-section statement, if the section is non-empty
    section = _section_of_text(stmt_text)
    anchor = None
    for st in sd.body:
        if _section_of_node(st) == section and not getattr(st, "clip", ""):
            anchor = st             # a line of a `clip` stands in the block of the clip
    if anchor is not None:
        line_start = _offset_at(source, anchor.end_line, 1)
        nl = source.find("\n", line_start)
        at = len(source) if nl < 0 else nl + 1
        lead = "" if nl >= 0 else "\n"
        edited = source[:at] + f"{lead}{indent}{stmt_text}\n" + source[at:]
        _gate(source, edited, base_dir, "insert_statement")
        return edited, {"line": source.count("\n", 0, at) + (1 if nl >= 0 else 2)}

    brace = _brace_off(source, sd)
    bol = source.rfind("\n", 0, brace) + 1
    if source[bol:brace].strip() == "":            # `}` opens its own line (normal)
        edited = source[:bol] + f"{indent}{stmt_text}\n" + source[bol:]
        ins_line = source.count("\n", 0, bol) + 1
    else:                                          # inline `{ … }` — break it out
        edited = source[:brace] + f"\n{indent}{stmt_text}\n" + source[brace:]
        ins_line = source.count("\n", 0, brace) + 2
    _gate(source, edited, base_dir, "insert_statement")
    return edited, {"line": ins_line}


def extract_to_let(source, span, name, ann=None, shape=None, base_dir=None):
    """Hoist the sub-expression at `span` (a 1-based (line, col, end_line, end_col)
    tuple, e.g. an unnamed boolean cutter's AST node span) into a fresh
    `let <name>[: <ann>] = <that text>` placed just before its owning statement,
    and replace the inline occurrence with `<name>`.

    This is the NAMING PATH: it turns an unnamed operand into a named one so the
    synthesizer can author `faces from <name>` against it (isolable-if-named).
    The extracted text is spliced verbatim — no re-serialization — so it is
    round-trip-safe by construction. Returns (new_source, {"name", "let_line"});
    raises on a bad identifier, a name collision, or a failed checker gate."""
    if not _IDENT.match(name or ""):
        raise ValueError(f"{name!r} is not a valid identifier")
    nodes = _parse(source)
    sd = _find_shape(nodes, shape)
    if name in _bound_names(nodes, sd):
        raise ValueError(f"name {name!r} is already bound in this scope")
    owner = _owning_stmt(sd, span)
    if owner is None:
        raise ValueError("span is not inside a statement of the shape")
    s_off = _offset_at(source, span[0], span[1])
    e_off = _offset_at(source, span[2], span[3])
    if e_off <= s_off:
        raise ValueError("empty extraction span")
    expr_text = source[s_off:e_off]
    # The new `let` stands outside the closures of the statement. A name that one
    # of them binds has a different value there, or no value.
    at = tuple(int(v) for v in span)
    read = [n.id if isinstance(n, A.Name) else n.head for n in _walk(owner)
            if isinstance(n, (A.Name, A.Call)) and n.end_line
            and at[:2] <= (n.line, n.col) and (n.end_line, n.end_col) <= at[2:]]
    for n in [*read, name]:
        if isinstance(n, str) and bound_inside(owner, at, n):
            raise ValueError(f'"{n}" is bound inside this statement — '
                             "the expression cannot move out of it")

    # a `clip` and a `sequence` hold `animate` lines alone, so the `let` goes before them
    o_at = getattr(owner, "clip_at", None) or (owner.line, owner.col)
    o_at = next(((s.line, s.col) for s in sd.body if o_at in getattr(s, "steps_at", ())), o_at)
    o_off = _offset_at(source, *o_at)
    o_bol = source.rfind("\n", 0, o_off) + 1
    indent = source[o_bol:o_off]
    if indent.strip():                             # owner shares its line — indent by col
        indent = " " * (o_off - o_bol)
    ann_txt = f": {ann}" if ann else ""
    let_line = f"{indent}let {name}{ann_txt} = {expr_text}\n"

    edited = _apply(source, [(o_bol, o_bol, let_line), (s_off, e_off, name)])
    _gate(source, edited, base_dir, "extract_to_let")
    return edited, {"name": name, "let_line": source.count("\n", 0, o_bol) + 1}


def delete_statement(source, line, col, base_dir=None):
    """Remove the statement at (line, col), including its own line(s). Pure span
    removal — no generation. Returns (new_source, {"removed": <text>}); raises if
    no statement is found there or the result fails the gate."""
    nodes = _parse(source)
    st = _stmt_at(nodes, int(line), int(col))
    if st is None:
        raise ValueError(f"no statement at {line}:{col}")
    s_off = _offset_at(source, st.line, st.col)
    bol = source.rfind("\n", 0, s_off) + 1
    end = _offset_at(source, st.end_line, st.end_col)
    eol = source.find("\n", end)
    eol = len(source) if eol < 0 else eol + 1
    edited = source[:bol] + source[eol:]
    _gate(source, edited, base_dir, "delete_statement")
    return edited, {"removed": source[bol:eol]}


def replace_statement(source, line, col, new_stmt_text, base_dir=None):
    """Replace the statement at (line, col) IN PLACE with `new_stmt_text` — a span
    splice over exactly the statement's own extent, so its leading indent and every
    surrounding line stay byte-identical and the statement keeps its position (and
    therefore its section). This is the repaint / retarget primitive. Returns
    (new_source, {"line": <1-based statement line>}); raises if no statement is found
    there or the result fails the checker gate."""
    nodes = _parse(source)
    st = _stmt_at(nodes, int(line), int(col))
    if st is None:
        raise ValueError(f"no statement at {line}:{col}")
    s_off = _offset_at(source, st.line, st.col)
    e_off = _offset_at(source, st.end_line, st.end_col)
    edited = source[:s_off] + new_stmt_text + source[e_off:]
    _gate(source, edited, base_dir, "replace_statement")
    return edited, {"line": st.line}


def _norm_sel(text):
    """Whitespace-normalized selector text, for matching a finish target regardless
    of incidental spacing."""
    return " ".join(text.split())


def _finish_on_target(sd, source, selector):
    """The FinishStmt in `sd` whose target selector source-text matches `selector`
    (whitespace-normalized), or None — the finish a repaint REPLACES in place rather
    than stacking a duplicate on the same region (which the checker flags
    N-FINISH-OVERRIDE, silently killing the earlier one)."""
    want = _norm_sel(selector)
    for st in sd.body:
        if not isinstance(st, A.FinishStmt) or st.target is None:
            continue
        t = st.target
        cur = source[_offset_at(source, t.line, t.col):
                     _offset_at(source, t.end_line, t.end_col)]
        if _norm_sel(cur) == want:
            return st
    return None


def upsert_finish(source, selector, material, shape=None, base_dir=None):
    """Author `finish (<selector>) with:<material>` the way a paint gesture means it:
    if a finish already targets this exact region, REPLACE it in place (repaint — keep
    its position, any `inside:` and any `uv:` hint, just swap the material); otherwise INSERT one,
    grouped with the finish run. Returns (new_source, info) with `info["replaced"]`.
    Raises on a failed checker gate."""
    nodes = _parse(source)
    sd = _find_shape(nodes, shape)
    existing = _finish_on_target(sd, source, selector)
    keep = ""
    if existing is not None and existing.inside is not None:
        # the paint covers; what fills the part stays
        i = existing.inside
        text = source[_offset_at(source, i.line, i.col):_offset_at(source, i.end_line, i.end_col)]
        keep = f" inside:{text}" if _IDENT.match(text) else f" inside:({text})"
    if existing is not None and existing.uv:
        keep += f" uv:{existing.uv}"
    # a bare NAME target (a part or a named `surface`) reads cleanly unparenthesized;
    # a selector expression needs the parens to bind `with:` correctly.
    tgt = selector.strip() if _IDENT.match(selector.strip()) else f"({selector})"
    stmt = f"finish {tgt} with:{material}{keep}"
    if existing is not None:
        edited, info = replace_statement(source, existing.line, existing.col, stmt,
                                         base_dir=base_dir)
        info["replaced"] = True
        return edited, info
    edited, info = insert_statement(source, stmt, shape=shape, base_dir=base_dir)
    info["replaced"] = False
    return edited, info


def name_surface(source, name, selector, shape=None, base_dir=None):
    """Author `surface <name> = <selector>` — a first-class NAMED FACE region: a reusable
    handle you can finish, mount on, or reference again. It binds GEOMETRY only — never a
    material/texture (appearance stays in `finish`; see agent-plans/completed/2026-07-07-face-selection-and-paint.md).
    Grouped with the geometry section (insert_statement). Returns (new_source, {"line"}).
    Raises on a bad identifier, a name collision, or a failed checker gate."""
    if not _IDENT.match(name or ""):
        raise ValueError(f"{name!r} is not a valid identifier")
    nodes = _parse(source)
    sd = _find_shape(nodes, shape)
    if name in _bound_names(nodes, sd):
        raise ValueError(f"name {name!r} is already bound in this scope")
    return insert_statement(source, f"surface {name} = {selector}",
                            shape=shape, base_dir=base_dir)
