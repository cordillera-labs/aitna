#!/usr/bin/env python3
"""
fuzz_sem — randomized Python<->Rust SEMANTIC-CHECKER differential fuzzer.

Where `fuzz_equiv` diffs the Python AST parser against the frozen PEG (a
Python<->Python *parser* check), this diffs the two *checkers*: the Python
reference (`aitna.checker.check_text`) against the Rust port
(`aitna check --json`, post-freeze front end). It reuses `fuzz_equiv`'s
generator wholesale.

NOTE (parser migration, 2026-07-23): `check_text` now parses via `parse_any`
(post-freeze-first — see aitna/parse_any.py), so it reads the FULL post-freeze
grammar the generator targets. The `common-subset sanitizer` below is therefore
now CONSERVATIVE, not required — measured generator-gap is 0 (every generated
program parses under both front ends). Widening/removing the sanitizer to fuzz
the full post-freeze grammar against Rust is a stage-4 opportunity (TECH_DEBT
"the pre/post-freeze parser split").

    prog  = fuzz_equiv.gen_program(Random(seed))   # a random structurally-valid AST
    src   = emit_postfreeze.emit_program(prog)      # print it as post-freeze source
    py    = check_text(src, …)                       # reference diagnostics (a code SET)
    rs    = aitna check --json [--styles=all] <f>    # Rust diagnostics (a code SET)
    assert set(py) <= set(rs)                        # STRICT SUPERSET, per-code presence

The GENERATED AST is independent ground truth (no parser produced it). Because
the source is post-freeze syntax fed to BOTH the pre-freeze reference parser and
the post-freeze Rust parser, the two front ends must agree on the COMMON SUBSET
the generator stays inside; a parse-accept split is a real finding (a generator
gap to constrain, or a genuine parser-port divergence).

THE STRICT-SUPERSET INVARIANT (Alex's call). Rust tooling codes must be a strict
SUPERSET of the reference's: for every program, every distinct code the reference
emits MUST also be emitted by Rust — ZERO Python-only codes. Rust emitting EXTRA
codes is FINE and expected (the decided `rust-more-exhaustive` divergence, kept
permanently — DECISIONS.md — Rust descends into unknown-call subtrees the Python
reference's error-recovery stops short of). So the comparison is PER-CODE PRESENCE
(sets, not multisets): counts may differ, distinct codes may only GROW. There is
no differential-blind ledger anymore — the port emits every reference code, and
the S-* tier is proven by running the gate with styles ON on BOTH sides too.

STYLE modes. The gate runs twice: styles OFF (reference `styles=None`, Rust
`check --json`) and styles ON (reference `styles=["all"]`, Rust `check --json
--styles=all`). The superset must hold in both.

Categories:
  missing        — a Python-only code (Rust emits nothing of it): a superset
                   VIOLATION, the only hard failure besides `rust-reject`.
  generator-gap  — pre-freeze rejected a construct outside the common subset
                   (NON-fatal residue, tallied for visibility).
  rust-reject    — Python parsed, Rust rejected (a real parser-port bug).

Run:  python3 -m grammar_freeze.fuzz_sem            # 5000 iters × 2 style modes
      python3 -m grammar_freeze.fuzz_sem 20000      # N iters
      python3 -m grammar_freeze.fuzz_sem --seed 123 # replay one seed (verbose)
"""
from __future__ import annotations

import json
import os
import subprocess
import sys
import tempfile
from collections import Counter
from random import Random

from aitna import ast as A
from aitna.checker import check_text
from grammar_freeze import emit_postfreeze as E
from grammar_freeze import fuzz_equiv as F

# ------------------------------------------------------------------ repo paths
_HERE = os.path.dirname(os.path.abspath(__file__))
REPO = os.path.dirname(_HERE)
RUST_BIN = os.path.join(REPO, "rust", "target", "debug", "aitna")

# ------------------------------------------------------------ checker adapters
# STYLE mode. The gate runs in BOTH: styles OFF (reference `styles=None`, Rust
# `check --json`) and styles ON (reference `styles=["all"]`, Rust `check --json
# --styles=all`). Both must satisfy the superset invariant, so the S-* tier's
# capability parity is proven alongside the always-on E-/I-/N-/W- tiers.
def py_codes(src: str, styled: bool):
    """(parsed, set[code]) from the reference. PER-CODE PRESENCE (a set, not a
    multiset): the strict-superset invariant is about which codes appear, not how
    many times — Rust may emit MORE of a code (the decided `rust-more-exhaustive`
    divergence, DECISIONS.md), only NEVER fewer distinct codes than the reference."""
    r = check_text(src, improvements=True, notices=True,
                   styles=["all"] if styled else None)
    return r.parsed, {d.code for d in r.diagnostics}


def _rust_batch(sources, styled):
    """Run `aitna check --json [--styles=all]` over a batch in ONE subprocess.
    Returns a list of (parsed, set[code]) aligned to `sources`."""
    paths, tmpdir = [], tempfile.mkdtemp(prefix="fuzz_sem_")
    for i, src in enumerate(sources):
        p = os.path.join(tmpdir, f"p{i}.aitna")
        with open(p, "w", encoding="utf-8") as f:
            f.write(src)
        paths.append(p)
    cmd = [RUST_BIN, "check", "--json"] + (["--styles=all"] if styled else []) + paths
    try:
        out = subprocess.run(cmd, capture_output=True, text=True, check=False)
    finally:
        for p in paths:
            try:
                os.unlink(p)
            except OSError:
                pass
        try:
            os.rmdir(tmpdir)
        except OSError:
            pass
    lines = [ln for ln in out.stdout.splitlines() if ln.strip()]
    if len(lines) != len(sources):
        raise RuntimeError(
            f"rust emitted {len(lines)} envelopes for {len(sources)} files "
            f"(stderr: {out.stderr[:400]!r})"
        )
    res = []
    for ln in lines:
        env = json.loads(ln)
        if env.get("parsed"):
            res.append((True, {d["code"] for d in env["diags"]}))
        else:
            res.append((False, set()))
    return res


def classify(py_parsed, py_c, rs_parsed, rs_c):
    """Return a violation dict or None if the STRICT-SUPERSET invariant holds.

    The invariant (Alex's call): for every program, `python_codes ⊆ rust_codes`
    (PER-CODE PRESENCE). Every distinct code the reference emits MUST also be
    emitted by Rust; Rust emitting EXTRA codes is fine (the decided
    `rust-more-exhaustive` divergence — DECISIONS.md). A `missing` set (Python
    emits a code Rust does not) is a HARD failure."""
    if py_parsed != rs_parsed:
        # Python (pre-freeze) is the NARROWER front end: a program it rejects while
        # Rust accepts is the generator straying outside the common subset —
        # expected residue, not a port bug. But a program Python ACCEPTS and Rust
        # REJECTS means the post-freeze parser is stricter than the common subset —
        # a real parser-port bug that MUST surface.
        if py_parsed and not rs_parsed:
            return {"kind": "rust-reject",
                    "detail": "python parsed, RUST rejected (port stricter)"}
        return {"kind": "generator-gap",
                "detail": "python (pre-freeze) rejected, rust parsed"}
    if not py_parsed:
        return None  # both rejected — agreement.
    missing = py_c - rs_c
    if missing:
        return {"kind": "missing", "missing": sorted(missing),
                "extra": sorted(rs_c - py_c)}
    return None  # superset holds (Rust ⊇ Python; extra Rust codes allowed).


# --------------------------------------------------- common-subset sanitizer
# `fuzz_equiv.gen_program` targets the FULL post-freeze grammar (the Rust
# front end). HISTORICALLY the reference `check_text` used the PRE-freeze parser,
# which accepted only a narrower COMMON SUBSET, so feeding raw generated source
# rejected ~90% ("generator strayed outside the common subset", not port bugs),
# starving the checker comparison — hence this sanitizer, which rewrites a
# generated AST into that common subset so most programs parse under BOTH front
# ends. As of the parser migration (check_text -> parse_any, post-freeze) the
# reference reads the full grammar too, so several of these narrowings became
# CONSERVATIVE (generator-gap measured 0). The obsolete ones — 1, 4, 7 below —
# were RETIRED 2026-07-24 after a fuzz recon confirmed the strict-superset
# invariant still holds without them at N=8000×2 (both style modes); dropping
# them widens coverage. The rest remain: each was pinned empirically
# (grammar_freeze probes) to a real front-end divergence and relaxing it only
# yields `generator-gap` residue (2/3/6) or an emit crash (5), OR masks a genuine
# reference-parser defect (8). Numbering is kept STABLE (the `# (N)` code tags
# reference it) — the retired numbers are simply gone.
#
#   1. RETIRED 2026-07-24 (was: strip EmptyLit sort). The reference now accepts
#      the sorted `empty(Sort)` call form, so keeping the sort round-trips clean.
#   2. Closures as values — post-freeze has first-class `{ x -> … }` closure
#      literals; the reference still rejects a closure in expression position, so
#      relaxing this only adds generator-gap residue. Replace every Closure with
#      a plain name.
#   3. `param name: Sort` — SORTs are capitalized reserved words post-freeze but
#      the `param` grammar wants a lowercase IDENT kind, so no capital-Sort param
#      round-trips (generator-gap). Rewrite the ParamStmt as a plain `let`.
#   4. RETIRED 2026-07-24 (was: annotate every unannotated fn param to avoid a
#      spurious E-BIND). Both front ends now emit E-BIND for an unannotated param,
#      so the superset holds and the annotation is no longer needed.
#   5. Nested clauses / of-blocks — a call's `on/along/from/with` clause or
#      `of { … }` block only attaches at a statement's top operand; nested inside
#      a bigger expression the reference rejects (residue), and an of-block body
#      is a Closure that rule 2's rewrite turns into a Name the emitter chokes on.
#      Strip call clauses/blocks. (Widening the mount `on`-clause family for
#      SORT-rejection coverage is a GENERATOR change, not a sanitizer relax —
#      see the fuzz_sem TODO.)
#   6. Param-kind joint DOF (`-> d: Sort`) — SORT-casing again (generator-gap);
#      keep the derived DOF form (`-> d = expr`) only.
#   7. RETIRED 2026-07-24 (was: collapse `neg(neg(x))`). The post-freeze lexer no
#      longer reads glued `--x` as a `--` line comment, so double negation
#      round-trips.
#   8. Bare-result fn block body — the reference mis-parses a SINGLETON block
#      `fn f() = { result X }` as a `result(...)` CALL (spurious E-NAME), never
#      seeing X's structure. This is a `parser_postfreeze` defect, not a semantic
#      one; the rule masks it (collapse to `fn f() = X`) until the parser is
#      fixed — see RESEARCH.md.


def _sanitize(node):
    if isinstance(node, list):
        return [_sanitize(n) for n in node]
    if not isinstance(node, A.Node):
        return node
    t = type(node).__name__
    if t == "Closure":                                  # (2)
        return A.Name(id="v0")
    if t == "ParamStmt":                                # (3)
        val = node.default if node.default is not None else A.Num(val=1)
        return A.LetStmt(name=node.name, ann=None, expr=_sanitize(val))
    for f, v in list(vars(node).items()):
        if f in ("line", "col"):
            continue
        if isinstance(v, A.Node):
            setattr(node, f, _sanitize(v))
        elif isinstance(v, list):
            setattr(node, f, [_sanitize(x) for x in v])
        elif isinstance(v, dict):
            setattr(node, f, {k: _sanitize(x) for k, x in v.items()})
    if t == "FnStmt":                                   # (8)
        if type(node.body).__name__ == "Block":
            node.body = node.body.result
    if t == "Call":                                     # (5)
        node.clause_expr = {}
        node.blocks = {}
    if t == "JointStmt" and getattr(node, "dof_kind", None):  # (6)
        node.dof_kind = None
        node.dof_domain = None
        node.dof_default = None
        node.dof_expr = A.Num(val=1)
    return node


# ---------------------------------------------------- mount sort-perturbation lever
# The base generator (`fuzz_equiv.gen_program`) only ever emits the call heads in
# `fuzz_equiv.HEADS` (`h0…gen`) and NEVER the mount/layout heads (`grid`/`ring`/…),
# so the whole `_check_mount` HOST-sort family is unreachable by plain sanitizer
# relaxation — the mount-host E-SORT gap shipped unported precisely because nothing
# generated `<layout> on <non-Surface>`. This lever injects one deliberately
# mis-sorted mount into a program's shape body, POST-`_sanitize` (so rule 5 does not
# strip the `on` clause), exercising the ported host-sort E-SORT and closed-shell
# E-CAP branches under the strict-superset gate. The remaining `_check_mount` E-CAP
# hosts (holed-flat non-convex; metric pitch on a curved face) are NOT emitted yet —
# their Rust branches are still unported (see TECH_DEBT / the fuzz_sem TODO), so
# generating them would trip a KNOWN `missing E-CAP` rather than hunt a new gap.
_MOUNT_HEADS = ["grid", "ring", "radial", "linear", "map", "scatter"]


def _cube(size=1.0):
    v = A.VecLit(items=[A.Num(val=size), A.Num(val=size), A.Num(val=size)])
    return A.Call(head="cube", pos=[v], named={}, clause_expr={}, blocks={})


def _cyl():
    return A.Call(head="cyl", pos=[A.Num(val=1), A.Num(val=2)],
                  named={}, clause_expr={}, blocks={})


def _selector_host(rng):
    """A curved surface SELECTOR (`conical|spherical|tubular on <solid>`) — a Surface
    whose chart is normalized-only, so a metric `gap:` on the mount is E-CAP."""
    sel = F.pick(rng, ["conical", "spherical", "tubular"])
    return A.Call(head=sel, pos=[], named={}, clause_expr={"on": _cyl()}, blocks={})


def _holed_host(rng):
    """A holed / non-convex flat Surface (annulus / sector) — a Surface, but its
    chart centre is in the void → E-CAP."""
    if rng.random() < 0.5:
        return A.Call(head="annulus", pos=[A.Num(val=0.5), A.Num(val=1)],
                      named={}, clause_expr={}, blocks={})
    return A.Call(head="sector", pos=[A.Num(val=1), A.Num(val=0), A.Num(val=1.5)],
                  named={}, clause_expr={}, blocks={})


def _inject_mount_probe(prog, rng):
    """Append one deliberately mis-sorted mount `part` to the program's shape body
    (`gen_program` always ends with exactly one ShapeDef), exercising one of the
    four `_check_mount` rejection branches: non-Surface host (E-SORT), closed shell,
    holed-flat, and metric-`gap`-on-a-curved-selector (all E-CAP)."""
    shape = prog[-1]
    if type(shape).__name__ != "ShapeDef":
        return
    head = F.pick(rng, _MOUNT_HEADS)
    named = {}
    k = rng.randrange(4)
    if k == 0:                                              # non-Surface → E-SORT
        host = A.Num(val=F.pick(rng, [1, 2, 0.5])) if rng.random() < 0.5 else _cube()
    elif k == 1:                                            # closed shell → E-CAP
        host = A.Unary(op="∂", operand=_cube())
    elif k == 2:                                            # holed-flat → E-CAP
        host = _holed_host(rng)
    else:                                                   # metric on curved → E-CAP
        head = "grid"                                       # a head that accepts `gap:`
        named = {"gap": A.Num(val=0.1)}
        host = _selector_host(rng)
    call = A.Call(head=head, pos=[], named=named, clause_expr={"on": host},
                  blocks={"of": A.Closure(params=[], body=_cube(0.1))})
    shape.body.append(A.PartStmt(name="_mnt", expr=call))


# ---------------------------------------------------- CSG sort/cap lever
# Sibling of the mount lever, for the CSG / shape-operation operand family (the big
# `match h` in sem.rs `_inf_Call` + the boolean Bin/Unary). Same rationale: the base
# generator's operands are heads `h0…gen` that type as **Any**, and Any is permissive
# — no sort/cap check ever fires on them. So this injects a `part _csg = <op>(<REAL
# typed primitives>)` POST-`_sanitize`, feeding genuine Solid / flat-Surface / Path
# operands so the two-part CSG contract actually trips: wrong operand SORT (E-SORT)
# and missing facet CAPABILITY (E-CAP / E-BIND). Each primitive's sort was verified
# against the reference before wiring.
def _p_solid(rng):
    """A Solid primitive (Field-carrying: cube/sphere carry FIELD, cyl too)."""
    return F.pick(rng, [
        lambda: A.Call(head="cube",
                       pos=[A.VecLit(items=[A.Num(val=1), A.Num(val=1), A.Num(val=1)])],
                       named={}, clause_expr={}, blocks={}),
        lambda: A.Call(head="cyl", pos=[A.Num(val=1), A.Num(val=2)],
                       named={}, clause_expr={}, blocks={}),
        lambda: A.Call(head="sphere", pos=[A.Num(val=1)],
                       named={}, clause_expr={}, blocks={}),
    ])()


def _p_surface(rng):
    """A flat (Planar) Surface region."""
    return F.pick(rng, [
        lambda: A.Call(head="disc", pos=[A.Num(val=1)], named={}, clause_expr={}, blocks={}),
        lambda: A.Call(head="quad", pos=[A.Num(val=1), A.Num(val=1)],
                       named={}, clause_expr={}, blocks={}),
        lambda: A.Call(head="annulus", pos=[A.Num(val=0.5), A.Num(val=1)],
                       named={}, clause_expr={}, blocks={}),
    ])()


def _p_open_path(rng):
    """An OPEN Path (not Closed)."""
    return F.pick(rng, [
        lambda: A.Call(head="arc", pos=[A.Num(val=1), A.Num(val=0), A.Num(val=1)],
                       named={}, clause_expr={}, blocks={}),
        lambda: A.Call(head="segment",
                       pos=[A.VecLit(items=[A.Num(val=0), A.Num(val=0), A.Num(val=0)]),
                            A.VecLit(items=[A.Num(val=1), A.Num(val=0), A.Num(val=0)])],
                       named={}, clause_expr={}, blocks={}),
    ])()


def _p_closed_path(rng):
    """A CLOSED Path (a loop)."""
    return A.Call(head="circle", pos=[A.Num(val=1)], named={}, clause_expr={}, blocks={})


def _p_any(rng):
    """Any of the four typed operand families — for uniform head × sort rotation."""
    return F.pick(rng, [_p_solid, _p_surface, _p_open_path, _p_closed_path])(rng)


def _inject_csg_probe(prog, rng):
    """Append one `part _csg = <csg-op>(<real typed operands>)` to the shape body,
    rotating head × operand-sort combos across the CSG contract. Covers unary `∂`,
    binary `∪/∩/∖` (mixed sorts), and the prefix heads — the sort gates (E-SORT) and
    the facet-capability gates (E-CAP/E-BIND)."""
    shape = prog[-1]
    if type(shape).__name__ != "ShapeDef":
        return

    def call(head, pos, named=None, clause=None):
        return A.Call(head=head, pos=pos, named=named or {},
                      clause_expr=clause or {}, blocks={})

    k = rng.randrange(13)
    if k == 0:      # loft topological agreement — open Path vs closed loop / Surface
        a = _p_open_path(rng)
        b = F.pick(rng, [_p_closed_path, _p_surface])(rng)
        if rng.random() < 0.5:
            a, b = b, a
        expr = call("loft", [a, b])
    elif k == 1:    # faces from <INLINE operand> — not a named ref → E-BIND (+E-SORT if !Solid)
        src = _p_any(rng)
        expr = call("faces", [], clause={"from": src})
    elif k == 2:    # faces <non-solid> → E-CAP/E-SORT ; faces <solid> ok
        expr = call("faces", [_p_any(rng)])
    elif k == 3:    # extrude / thicken / shell / fill — build-up sort gates
        head = F.pick(rng, ["extrude", "thicken", "shell", "fill"])
        expr = call(head, [_p_any(rng)])
    elif k == 4:    # boolean ∪/∩/∖ over two typed operands (mixed sorts)
        op = F.pick(rng, ["∪", "∩", "∖"])
        expr = A.Bin(op=op, left=_p_any(rng), right=_p_any(rng))
    elif k == 5:    # boundary ∂ of a typed operand
        expr = A.Unary(op="∂", operand=_p_any(rng))
    elif k == 6:    # smoothmin — Field-operand gate (a non-field solid → E-CAP)
        expr = call("smoothmin", [_p_solid(rng), _p_solid(rng)])
    elif k == 7:    # weld — uniform-group / planar-surface / rounded-field gates
        a, b = _p_any(rng), _p_any(rng)
        named = {"fillet": A.Num(val=0.1)} if rng.random() < 0.5 else {}
        expr = call("weld", [a, b], named=named)
    elif k == 8:    # bridge — needs two Solids
        expr = call("bridge", [_p_any(rng), _p_any(rng)])
    elif k == 9:    # cap / caps — end cap of a Solid host
        host = _p_any(rng)
        expr = call(F.pick(rng, ["cap", "caps"]), [], clause={"on": host})
    elif k == 10:   # sweep — profile along a rail (Path wanted)
        expr = call("sweep", [_p_any(rng)], clause={"along": _p_any(rng)})
    elif k == 11:   # revolve / round / offset / hull / bounds / section
        head = F.pick(rng, ["revolve", "round", "offset", "hull", "bounds", "section"])
        expr = call(head, [_p_any(rng)])
    else:           # curved-face selector on a host
        head = F.pick(rng, ["cylindrical", "conical", "spherical", "tubular"])
        expr = call(head, [], clause={"on": _p_any(rng)})
    shape.body.append(A.PartStmt(name="_csg", expr=expr))


# ------------------------------------------------------------ one program
# ---------------------------------------------------- finish / relief lever
# Third sibling of the mount / CSG levers, for the finish/relief STATEMENT-validation
# family (`check_finish` / `check_relief`) PLUS the adjacent charted-mark host gates
# (`_inf_charted_embed`) that feed relief. Unlike the single-expression mount/CSG
# probes, these statements reference NAMED things that must be in scope, so the probe
# appends a SELF-CONTAINED cluster (unique `_fr*` names) to the shape body: a part, a
# face selector, a valid charted mark, a material — then ONE deliberately-malformed
# statement rotating the invalid dimension. All names are AST-built POST-`_sanitize`
# (the `on`/`@` clauses would otherwise be stripped by rule 5). The gates hit:
#   finish uv:<bad>            → E-DELIM  (check_finish)
#   emboss/engrave depth:<=0   → E-CONSTR (check_relief)
#   emboss depth:<animated>    → E-ANIM   (check_relief)
#   emboss on a Surface-shell  → E-CAP    (check_relief host-part)
#   mark on a whole Solid      → E-SORT   (_inf_charted_embed)
#   mark on a non-Surface      → E-SORT   (_inf_charted_embed)
#   mark profile ≠ disc/quad   → E-CAP    (_inf_charted_embed)
#   mark on a closed shell     → E-CAP    (_inf_charted_embed)
def _fr_vec(*xs):
    return A.VecLit(items=[A.Num(val=x) for x in xs])


def _fr_call(head, pos=None, named=None, clause=None):
    return A.Call(head=head, pos=pos or [], named=named or {},
                  clause_expr=clause or {}, blocks={})


def _fr_planar_on(part_name):
    """A `planar(normal:(0,0,1)) on <part>` FACE selector — a chartable Surface."""
    return _fr_call("planar", named={"normal": _fr_vec(0, 0, 1)},
                    clause={"on": A.Name(id=part_name)})


def _fr_mark(profile, host_name, at=(0.5, 0.5)):
    """A charted mark `(<profile> on <host>) @ (u,v)`."""
    prof = _fr_call(profile, pos=[A.Num(val=0.2)]) if profile == "disc" \
        else _fr_call(profile, pos=[A.Num(val=0.2), A.Num(val=0.4)])
    prof.clause_expr = {"on": A.Name(id=host_name)}
    return A.At(base=prof, coord=_fr_vec(*at))


def _inject_finish_relief_probe(prog, rng):
    """Append a self-contained finish/relief probe cluster to the shape body,
    rotating which validation dimension is malformed (see the family table above)."""
    shape = prog[-1]
    if type(shape).__name__ != "ShapeDef":
        return
    body = shape.body
    part = A.PartStmt(name="_frb", expr=_fr_call("cube", pos=[_fr_vec(1, 1, 1)]))
    top = A.SurfaceStmt(name="_frtop", expr=_fr_planar_on("_frb"))
    mat = A.LetStmt(name="_frm", ann=None,
                    expr=_fr_call("material", named={"name": A.Str(val="m")}))

    k = rng.randrange(8)
    if k == 0:                                       # finish uv:<bad> → E-DELIM
        bad = F.pick(rng, ["wobble", "spherical", "planar", "xyz"])
        body += [part, mat, A.FinishStmt(target=A.Name(id="_frb"),
                                         material=A.Name(id="_frm"), uv=bad)]
    elif k == 1:                                      # depth <= 0 → E-CONSTR
        mk = A.SurfaceStmt(name="_frmk", expr=_fr_mark("disc", "_frtop"))
        kind = F.pick(rng, ["emboss", "engrave"])
        d = F.pick(rng, [A.Num(val=0.0),
                         A.Unary(op="neg", operand=A.Num(val=F.pick(rng, [0.1, 1, 0.5])))])
        body += [part, top, mk,
                 A.ReliefStmt(kind=kind, target=A.Name(id="_frmk"), depth=d, material=None)]
    elif k == 2:                                      # animated depth → E-ANIM
        param = A.ParamStmt(name="_frd", kind="distance",
                            domain=A.Range(lo=A.Num(val=0), hi=A.Num(val=1)),
                            default=A.Num(val=0.2))
        anim = A.AnimateStmt(name="_frd", domain=A.Range(lo=A.Num(val=0), hi=A.Num(val=1)),
                             mode="", period=A.Num(val=1), rate=None, ease=None)
        mk = A.SurfaceStmt(name="_frmk", expr=_fr_mark("disc", "_frtop"))
        body += [param, anim, part, top, mk,
                 A.ReliefStmt(kind="emboss", target=A.Name(id="_frmk"),
                              depth=A.Name(id="_frd"), material=None)]
    elif k == 3:                                      # Surface-shell host → E-CAP
        shell = A.PartStmt(name="_frsh", expr=_fr_call("quad", pos=[A.Num(val=2), A.Num(val=2)]))
        stop = A.SurfaceStmt(name="_frtop", expr=_fr_planar_on("_frsh"))
        mk = A.SurfaceStmt(name="_frmk", expr=_fr_mark("disc", "_frtop"))
        body += [shell, stop, mk,
                 A.ReliefStmt(kind="emboss", target=A.Name(id="_frmk"),
                              depth=A.Num(val=0.1), material=None)]
    elif k == 4:                                      # mark on whole Solid → E-SORT
        body += [part, A.SurfaceStmt(name="_frmk", expr=_fr_mark("disc", "_frb"))]
    elif k == 5:                                      # mark on non-Surface → E-SORT
        arc = _fr_call("arc", pos=[A.Num(val=1), A.Num(val=0), A.Num(val=1)])
        prof = _fr_call("disc", pos=[A.Num(val=0.2)], clause={"on": arc})
        body += [A.SurfaceStmt(name="_frmk", expr=A.At(base=prof, coord=_fr_vec(0.5, 0.5)))]
    elif k == 6:                                      # profile ≠ disc/quad → E-CAP
        prof = F.pick(rng, ["annulus", "sector"])
        body += [part, top, A.SurfaceStmt(name="_frmk", expr=_fr_mark(prof, "_frtop"))]
    else:                                             # mark on closed shell → E-CAP
        shell = A.SurfaceStmt(name="_frsh", expr=A.Unary(op="∂", operand=A.Name(id="_frb")))
        body += [part, shell, A.SurfaceStmt(name="_frmk", expr=_fr_mark("disc", "_frsh"))]


def gen_src(seed: int) -> str:
    rng = Random(seed)
    prog = [_sanitize(s) for s in F.gen_program(rng)]
    # Per-seed choose which operand-family lever to inject (POST-sanitize, so the
    # probe's clauses/args survive rule 5): the mount HOST-sort family, the CSG /
    # shape-op family, or the finish/relief statement family. All drive the
    # strict-superset gate.
    r = rng.random()
    if r < 0.34:
        _inject_mount_probe(prog, rng)
    elif r < 0.67:
        _inject_csg_probe(prog, rng)
    else:
        _inject_finish_relief_probe(prog, rng)
    return E.emit_program(prog)


def run_batch(seeds, styled):
    """Yield (seed, src, violation_or_None) for a batch of seeds in one STYLE mode."""
    srcs, ok = [], []
    for s in seeds:
        try:
            srcs.append(gen_src(s))
            ok.append(s)
        except Exception as ex:                       # emit crash — skip, report
            yield (s, None, {"kind": "emit-crash",
                             "detail": f"{type(ex).__name__}: {ex}"})
    if not srcs:
        return
    rust = _rust_batch(srcs, styled)
    for s, src, (rp, rc) in zip(ok, srcs, rust):
        try:
            pp, pc = py_codes(src, styled)
        except Exception as ex:
            yield (s, src, {"kind": "py-crash",
                            "detail": f"{type(ex).__name__}: {ex}"})
            continue
        yield (s, src, classify(pp, pc, rp, rc))


# ------------------------------------------------------------ regressions
# Saved seeds pinning divergences the fuzzer found, so they stay covered even if
# the generator's RNG stream shifts. Mirror of `fuzz_equiv.run_regressions`. Each
# entry is (name, seed); a regression FAILS if that seed now diverges. (Empty
# until the fuzzer earns entries — a clean run adds none.)
_REGRESSION_SEEDS: list = [
    # Gap-#1 (value-binding cycle → E-CONSTR) reproducers the port closed. Each
    # program's ONLY E-CONSTR is a `let`/`part`/`surface` self-cycle the reference
    # emits and the Rust port now matches; before `check_binding_cycles` landed
    # these were `missing E-CONSTR`.
    ("bind-cycle-surface-self", 24232),   # `surface v1 = (… v1[2] …)`
    ("bind-cycle-part-self", 24236),      # `part v0 = v0`
    ("bind-cycle-let-self", 24194),       # `let aa = (aa @ 1.5)..8 ∪ …`
    # Gap-#3 (`where`-must-be-boolean → E-CONSTR, `check_member` WhereStmt) the
    # port closed. A `where` whose predicate infers to any sort other than Bool/Any
    # fires; before this landed these were `missing E-CONSTR`. 24225 is the brief's
    # canonical reproducer (E-CONSTR among other codes); 24973 is a minimal
    # `where empty` whose ONLY code is the where-predicate E-CONSTR (EMPTY ∉
    # {Bool, Any}).
    ("where-predicate-empty-sort", 24973),  # `shape { where empty }`
    ("where-predicate-canonical", 24225),   # `where ∂ -"albedo" >= (…) |> h3`
    # Spin-desugaring cluster the port closed: a bare `spin` joint desugars (in
    # the reference PARSER) to a `hinge` whose DOF defaults to `<joint>: angle in
    # 0..tau` PLUS an implicit `animate <dof> loop`. Missing that desugar, Rust
    # over-emitted E-DOF (the bare spin's freed DOF read as unaccounted) AND
    # missed W-ANIM-DEAD (no implicit channel to analyze). Now matched.
    ("spin-desugar-anim-dead", 25719),      # `spin "lib/parts" on v0 to:empty`
    ("spin-desugar-degenerate-driver", 25966),  # `spin (∂ 100)`
    ("spin-desugar-reversed", 26137),       # `spin empty to:(∂ v1) reversed`
    ("spin-desugar-shadowed-name", 26092),  # `joint v4` shadowed by `let v4`
]


def run_regressions():
    bad = []
    if not _REGRESSION_SEEDS:
        return bad
    seeds = [s for _, s in _REGRESSION_SEEDS]
    # A regression fails if it violates the superset in EITHER style mode.
    results = {}
    for styled in (False, True):
        for s, _src, div in run_batch(seeds, styled):
            if div is not None and results.get(s) is None:
                results[s] = ("styles-on" if styled else "styles-off", div)
    for name, seed in _REGRESSION_SEEDS:
        hit = results.get(seed)
        if hit is not None:
            bad.append((name, seed, hit[1]))
    return bad


# ------------------------------------------------------------ banner
def _print_banner():
    print("=" * 70)
    print("FUZZ_SEM — strict-superset gate: for every program, "
          "python_codes ⊆ rust_codes")
    print("  (per-code presence; Rust may emit MORE — the decided "
          "`rust-more-exhaustive`")
    print("   divergence, DECISIONS.md — but NEVER fewer distinct codes). "
          "Run styles OFF")
    print("   AND ON, so the S-* tier's capability parity is proven too.")
    print("=" * 70)


def _ensure_binary():
    if not os.path.exists(RUST_BIN):
        print(f"building the Rust CLI ({RUST_BIN} missing)...")
        subprocess.run(
            ["cargo", "build", "-p", "aitna-cli"],
            cwd=os.path.join(REPO, "rust"), check=True,
        )


# ------------------------------------------------------------ driver
def _replay(seed: int) -> int:
    _print_banner()
    src = gen_src(seed)
    print(f"--- seed {seed} — emitted source ---\n{src}\n--- checkers ---")
    worst = 0
    for styled in (False, True):
        pp, pc = py_codes(src, styled)
        rp, rc = _rust_batch([src], styled)[0]
        mode = "ON " if styled else "OFF"
        print(f"[styles {mode}] python: parsed={pp} codes={sorted(pc)}")
        print(f"[styles {mode}] rust  : parsed={rp} codes={sorted(rc)}")
        div = classify(pp, pc, rp, rc)
        if div is None:
            extra = sorted(rc - pc) if pp and rp else []
            print(f"[styles {mode}] SUPERSET OK"
                  + (f"  (rust-extra: {extra})" if extra else ""))
        else:
            print(f"[styles {mode}] VIOLATION [{div['kind']}] {div}")
            worst = 1
    return worst


def main() -> int:
    args = sys.argv[1:]
    _ensure_binary()

    if "--seed" in args:
        seed = int(args[args.index("--seed") + 1])
        return _replay(seed)

    n = int(args[0]) if args and args[0].isdigit() else 5000
    _print_banner()

    reg = run_regressions()
    for name, seed, div in reg:
        print(f"  [REGRESSION FAIL] {name} (seed {seed}): {div['kind']}")

    base = 0x5E77
    BATCH = 500
    # `generator-gap` (pre-freeze rejected a construct outside the common subset)
    # is EXPECTED residue, not a failure — tallied for visibility only. A `missing`
    # (Python-only code) or `rust-reject` is a real superset violation that fails.
    NONFATAL = {"generator-gap"}
    fails = []
    nonfatal = Counter()
    for styled in (False, True):
        mode = "styles-on" if styled else "styles-off"
        for start in range(0, n, BATCH):
            seeds = [base + i for i in range(start, min(start + BATCH, n))]
            for seed, src, div in run_batch(seeds, styled):
                if div is None:
                    continue
                if div["kind"] in NONFATAL:
                    nonfatal[f"{mode}:{div['kind']}"] += 1
                    continue
                fails.append((seed, div, src))
                if len(fails) <= 25:
                    print(f"  [{mode} seed {seed}] {div['kind']}: {_short(div)}")

    by = Counter(d["kind"] for _, d, _ in fails)
    print(f"\n=== FUZZ_SEM: {n} programs × 2 style modes — "
          f"{len(fails)} superset violation(s); non-fatal: {dict(nonfatal)} "
          f"(generator-gap = pre-freeze rejected a construct outside the common "
          f"subset); {len(reg)} regression fail(s) ===")
    if fails:
        print("  by category:", dict(by.most_common()))
        first_seed = fails[0][0]
        print(f"  replay:  python3 -m grammar_freeze.fuzz_sem --seed {first_seed}")
    else:
        print("  clean — Rust is a strict SUPERSET of the reference for every "
              "parsed-in-both program, styles OFF and ON.")
    return 0 if not fails and not reg else 1


def _short(div) -> str:
    if "detail" in div:
        return div.get("detail", "")
    bits = []
    if div.get("missing"):
        bits.append(f"missing(python-only)={div['missing']}")
    if div.get("extra"):
        bits.append(f"rust-extra={div['extra']}")
    return " ".join(bits)


if __name__ == "__main__":
    sys.exit(main())
