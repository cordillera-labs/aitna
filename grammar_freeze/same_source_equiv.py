#!/usr/bin/env python3
"""
same_source_equiv — a SAME-SOURCE, near-zero-normalization, three-way parser
divergence REPORTER.

Motivation (the "canon hides divergence" trap): the retired structural_equiv
proved the pre-freeze RD parser agreed with the frozen PEG, but it did so
through a canonicaliser (`canon_ast`) tuned — rule by rule — to erase exactly
the fields the three parsers DISAGREE on (closure-param sort, Range-vs-Bin, and
√-sugar-vs-unary, all since RECONCILED; plus Num.ratio). The suite is green because the canon speaks every
dialect, not because the parsers emit the same tree. Every one of those erased
fields is READ by a real consumer (evaluator or checker), so "conformance-green"
does not imply "the production parser realises the same geometry".

This tool inverts that. It feeds ONE source string to all three parsers:

  * RD      — aitna.parser_postfreeze  (the hand-rolled reference; the AST the
              evaluator/checker actually consume — RENDER TRUTH)
  * PEG     — grammar_freeze.grammar_peg  (the structured grammar prototype)
  * RUST    — `aitna parse --json`  (the production parser, ported from the PEG)

encodes each native output (dataclass / tuple-tree / JSON) into ONE lossless
schema that drops NOTHING but source positions, then diffs the three encodings
structurally and REPORTS every divergence, grouped by signature. There is no
canon that equates representations: if two parsers emit different trees for the
same source, that IS the finding.

Known divergence classes are catalogued in ALLOW (with the reason each is a
genuine parser disagreement vs an intentional phase difference). `--strict`
exits non-zero on any divergence NOT in ALLOW, so this can graduate from a
reporter into a gate once the catalogued classes are reconciled.

Run:
  PYTHONPATH=. python3 -m grammar_freeze.same_source_equiv          # report
  PYTHONPATH=. python3 -m grammar_freeze.same_source_equiv -v       # + examples
  PYTHONPATH=. python3 -m grammar_freeze.same_source_equiv --strict # gate mode
  PYTHONPATH=. python3 -m grammar_freeze.same_source_equiv --probes-only

The RUST binary (`$AITNA_RUST_BIN`, default `rust/target/debug/aitna`) must be
NEWER than the Rust sources; a stale one is refused with exit 2
(`grammar_freeze/rust_bin.py`, `AITNA_ALLOW_STALE_BIN=1` to override). A MISSING
binary also exits 2, in every mode — never 0 — with a banner on stderr; without
it, this tool compares RD against PEG only, which is not the three-way check its
name promises. See RESEARCH.md, "`same_source_equiv` reports a skipped RUST
side, it does not hide it".

Exit codes (every mode):
  0  CLEAN      — all three parsers ran; no novel divergence, no parse error.
  1  DIVERGENCE — all three parsers ran; `--strict` found an uncatalogued
                  divergence class or parser disagreement (report mode still
                  returns 0 here — it is a report, not a gate; read the text).
  2  INCOMPLETE — the RUST binary is missing or stale. The comparison did not
                  run to completion. Never conflate this with 0.
"""
from __future__ import annotations
import glob
import json
import os
import subprocess
import sys

from aitna.parser_postfreeze import parse as rd_parse
from aitna import ast as A
from grammar_freeze import grammar_peg as G
from grammar_freeze import rust_bin as RB
from grammar_freeze.corpus import tested

RUST_BIN = os.environ.get('AITNA_RUST_BIN') or \
    os.path.join(os.path.dirname(__file__), '..', 'rust', 'target', 'debug', 'aitna')

# ---------------------------------------------------------------------------
# Curated probes: post-freeze source that exercises the divergence-prone nodes.
# Each is a whole program (the Rust CLI parses programs, not bare exprs).
# ---------------------------------------------------------------------------
PROBES = {
    'closure_sort':   's = shape {\n  part pad = cube(1)\n  anchor seat = point((0,0,1))\n'
                      '  part fam = place(ring(count:4, radius: 1)) of { i: index, f: Frame -> pad @ f }\n}\n',
    'range_domain':   's = shape {\n  param r: ratio in 0..1 = 0.5\n  part b = cube(r)\n}\n',
    'sqrt_sugar':     's = shape {\n  param r: ratio in 0..1 = 0.5\n  part g = box(sqrt(r))\n}\n',
    'sqrt_glyph':     's = shape {\n  param r: ratio in 0..1 = 0.5\n  part g = box(√r)\n}\n',
    # postfix angle units (§3.6): Unary("°") / Unary("◌") on a NUM, a ratio NUM and
    # a grouping; tighter than prefix `-` and `√`, `*` and `..`. `deg(…)` and
    # `turns(…)` stay Calls.
    'angle_units':    's = shape {\n  param q: angle in 0°..90° = 45°\n  let a = -0.25◌\n'
                      '  let b = (1/7)◌\n  let c = 2*(1 - 3)° + √4◌\n  let d = (25%◌)\n'
                      '  let e = deg(45) + turns(1/7)\n  let f = (0.5, 1)\n'
                      '  part b2 = cube(1) |> rotz(q)\n}\n',
    # unary/op-spelling guard: `-` must parse as Unary("neg"), and BOTH the `∂`
    # glyph and the `boundary` keyword as Unary("∂"), in all three parsers.
    'neg_op':         's = shape {\n  param lean: angle in -0.5..0.5 = -0.2\n  part b = cube(1)\n}\n',
    'boundary_op':    's = shape {\n  part a = cube(1)\n  let e1 = boundary(a)\n  let e2 = ∂ a\n}\n',
    # ratio (%) flag guard: the `%` suffix must survive as a RATIO in all three
    # parsers — RD carries `Num.ratio`, PEG/RUST keep the `%` in the raw literal
    # and the encoders infer it. The checker's `_inf_Num` returns RATIO vs SCALAR
    # off exactly this, so a dropped flag silently re-sorts the expression. Covers
    # the three spellings the corpus actually uses: a bare call argument, a
    # `param … = 20%` default, and a `%` on the right of a binary op.
    'ratio_percent':  's = shape {\n  param frac: ratio in 0..1 = 20%\n'
                      '  let w = 0.4 * 32%\n  part b = cube(50%)\n}\n',
    # an exponent (§1.3): the value is that of the same number with its digits, and a name
    # that starts with `e` ends the number
    'exponent':       's = shape {\n  param r: ratio in 0e0..1E0 = 2.5e-1\n  let e5 = 1e+2%\n'
                      '  let e = [1e-05, .5e1, 12.50E-1, 1e300, 1e-300]\n'
                      '  part b = cube(1e0) |> rotz(9e1°)\n}\n',
    'attach_flip':    's = shape {\n  part a = cube(1)\n  anchor seat = point((0,0,1))\n  attach a to:seat flip\n}\n',
    'spin_joint':     's = shape {\n  part pad = cube(1)\n  anchor hp = axis(segment((0,0,0),(0,0,1)))\n'
                      '  joint sw = spin pad to:hp -> t: angle in 0..tau\n}\n',
    'import_std':     'import std "threads" as t\nimport std "metal"\nimport "lib/std" as std\ns = shape {\n  part b = t.coil(1)\n}\n',
    'clean_call':     's = shape {\n  part b = cube(1)\n}\n',
    # The call form of an operator sign (GRAMMAR_SPEC §3.6) is lowered in each parser to the
    # tree of the sign, so no later pass sees the word.
    'sign_call_form': 's = shape {\n  part a = union(cube(1), sphere(1), cyl(1, 2))\n'
                      '  part b = cube(1) |> difference(sphere(1), cyl(1, 2)) |> move((0,0,1))\n'
                      '  part c = cube(1) ∖ intersect(a, b ∪ a) ∪ a\n'
                      '  let d = boundary(union(a, b)) @ 0.5\n'
                      '  let e = a |> boundary\n'
                      '  part f = ring(count: 3, radius: 1) of { intersect(a, union(a, b)) }\n'
                      '  part g = a\n    |> difference(b)\n'
                      '  part h = union(\n    a,\n    b,\n  )\n  emit [union(a, b)]\n}\n',
    # GRAMMAR_SPEC §1.6 cond 3: a physical newline is CONTINUATION when the first
    # token of the immediately next line is a binary operator from the cond-2 set
    # — which names `∪ ∩ ∖` explicitly, alongside the other cond-3 leaders.
    # `parser_postfreeze.py`'s LEAD_OPS (aitna/lexer_postfreeze.py) omitted the
    # three glyphs, so the RD reference raised E-PARSE on a line-initial `∖`
    # while grammar_peg.py and rust/aitna-core/src/lexer.rs already accepted it —
    # a same-source RD-vs-{PEG,RUST} parse divergence this probe pins shut.
    # A clause operand carries no clauses and no `@` of its own (GRAMMAR_SPEC, `operand`). The
    # RD reference gave the `of { … }` to the path, so the copies had no body (AF-210).
    'clause_after_clause': 's = shape {\n  part a = linear(count: 2) along rail of { cube(1) }\n}\n',
    'clause_after_from': 's = shape {\n  part a = faces from cutter on plate\n}\n',
    'at_after_clause': 's = shape {\n  part a = sweep(p) along rail @ 0.5\n}\n',
    # A value in parentheses takes the clauses of a call (GRAMMAR_SPEC §3.6). The RD reference
    # refused an operator form there, so a mark could not be a difference or a pipe (AF-335).
    'clause_after_paren': 's = shape {\n  part b = cube(1)\n  surface t = planar(normal: (0,0,1)) on b\n'
                          '  surface m = (disc(0.2) ∖ disc(0.1)) on t @ (30%, 50%)\n'
                          '  surface n = (quad(0.2, 0.1) |> round(0.02)) on t @ center\n}\n',
    'lead_continuation_setops': 's = shape {\n  let a: Solid = cube(1)\n'
                                 '    ∪ sphere(0.4)\n'
                                 '  let b: Solid = a\n'
                                 '    ∩ sphere(0.5)\n'
                                 '  let c: Solid = b\n'
                                 '    ∖ sphere(0.2)\n'
                                 '  part p = c\n}\n',
    # NOTE: relief (emboss/engrave) needs surface-mounting scaffolding; ReliefStmt.kind
    # coverage comes from the corpus run, not a standalone probe.
}

# ---------------------------------------------------------------------------
# Known-divergence catalogue. signature -> why. Under --strict, a divergence
# whose signature is here is tolerated; anything else fails the gate.
# ---------------------------------------------------------------------------
ALLOW = {
    # RECONCILED (freeze amendment 'keep the param sorts'): closure/param-sort,
    # fn/param-sort, fn/ret-sort now CONVERGE (all three parsers carry the sort).
    # RECONCILED (freeze amendment 'first-class range'): range/repr — PEG emits a
    # ('range', lo, hi) node and RUST an Expr::Range(lo, hi), both matching RD's
    # A.Range. The CSG tracer no longer special-cases Bin('..'). All three now
    # emit a first-class range; intentionally NOT in ALLOW so --strict fails if a
    # parser reverts to a '..' Bin.
    # RECONCILED (freeze amendment 'reconcile √ to a unary op'): unary/sqrt-sugar —
    # RD used to model √x as a sugared `sqrt` Call (Call.sugar); it now emits a
    # Unary("√") like PEG+RUST, and `sqrt(x)` stays a real Call in all three. The
    # `sugar` field is gone. Intentionally NOT in ALLOW so --strict fails if a
    # parser reverts √ to a Call.
    # RECONCILED-BY-MEASUREMENT (2026-07-23): num/ratio — the ratio (%) flag. RD
    # carries `Num.ratio`; PEG/RUST keep the `%` in the raw literal and the
    # encoders infer it. All three AGREE on every `%` literal in the corpus (the
    # gate sweeps 256 assets, and `%` is used freely — control_pedestal, cargo_drum,
    # progress_sign, decal_placard, hazard_rail, …) and on the `ratio_percent`
    # probe's three spellings (call arg / param default / RHS of a binary op).
    # It was in ALLOW as un-audited representation residue, not because it fires.
    # Intentionally NOT in ALLOW so --strict fails if a parser drops the flag —
    # which matters because the checker's `_inf_Num` returns RATIO vs SCALAR off it.
    'joint/spin-desugar':
        'PEG is a pure grammar (jkind stays "spin", no implicit animate); RD+RUST run the '
        'parse-time spin desugar (kind->hinge + synthesized Animate). INTENTIONAL phase '
        'difference, not a bug — the PEG has no desugar phase. This is the SOLE remaining '
        'catalogued class and is PERMANENT by design (RD == RUST; only the PEG prototype '
        'differs); see parser.rs desugar_spins + parser.py _desugar_spins. Never reconciled — '
        'this LIVE-PARSER divergence stays. The AST goldens (`gen_ast.py`, checked by Rust\'s '
        '`ast_parity` test) are a separate concern: they serialize the raw PEG tree, so '
        '`ast_canon.fold_spin_desugar_program` folds this same desugar into that tree at '
        'golden-generation time — RD/Rust and the PEG-AS-CANONICALIZED-FOR-GOLDENS phase-match, '
        'while `grammar_peg.py` itself is untouched.',
    # RECONCILED (freeze amendment 'reconcile to neg'): unary/op-spelling — `-`
    # negation and the `boundary` keyword now emit the RD-canonical Unary.op names
    # ('neg' and '∂') from the PEG (p_unary/p_operand via _UNARY_OP) and the Rust
    # parser (prefix_op). Every consumer already reads those names (evaluator.py:302,
    # checker.py `n.op == "neg"`/`"∂"`). Intentionally NOT in ALLOW so --strict fails
    # if a parser reverts to the raw glyph/keyword spelling.
    # RECONCILED (freeze amendment 'keep the let annotation'): let/ann-inference —
    # a `let name: Sort = …` annotation was parsed then DROPPED by the PEG (p_let)
    # and Rust (Stmt::Let carried no ann). Now the PEG emits a 4-wide
    # ('let', name, sort, expr) and Rust's Stmt::Let has `ann: Option<String>`,
    # both matching RD; the Rust checker wires check_let_ann (E-SORT on a sort that
    # contradicts the RHS). Intentionally NOT in ALLOW so --strict fails if the
    # annotation is dropped again.
}


# =========================================================================
# Encoders -> one lossless schema. Every node becomes a tuple whose head is a
# kind tag; children recurse. NOTHING is dropped but source line/col. Where a
# parser structurally LACKS a field (PEG has no closure sort), the encoder fills
# a sentinel (None), so the absence itself surfaces as a divergence.
# =========================================================================

# -------- RD (dataclass A.* ) --------
def enc_ast(n):
    if n is None:
        return None
    T = type(n).__name__
    if T == 'Num':      return ('num', _numval(n.val), bool(getattr(n, 'ratio', False)))
    if T == 'Name':     return ('name', n.id)
    if T == 'Str':      return ('str', n.val)
    if T == 'VecLit':   return ('vec', tuple(enc_ast(x) for x in n.items))
    if T == 'ListLit':  return ('list', tuple(enc_ast(x) for x in n.items))
    if T == 'ChoiceSet':return ('choice', tuple(enc_ast(x) for x in n.items))
    if T == 'Range':    return ('range', enc_ast(n.lo), enc_ast(n.hi))
    if T == 'EmptyLit': return ('empty', n.sort)
    if T == 'Bin':      return ('bin', n.op, enc_ast(n.left), enc_ast(n.right))
    if T == 'Pipe':     return ('pipe', enc_ast(n.left), enc_ast(n.right))
    if T == 'At':       return ('at', enc_ast(n.base), enc_ast(n.coord))
    if T == 'Unary':    return ('unary', n.op, enc_ast(n.operand))
    if T == 'FieldAcc': return ('field', enc_ast(n.base), n.name)
    if T == 'Subscript':return ('sub', enc_ast(n.base), enc_ast(n.index))
    if T == 'Closure':
        # BENIGN collapse: a paramless closure IS its body (no consumer distinguishes
        # it from a bare block). A closure WITH params keeps them — the sort is
        # load-bearing (evaluator _bind_stamp_params) and MUST surface.
        if not n.params:
            return enc_ast(n.body)
        params = tuple((p, s) for (p, s) in n.params)
        return ('closure', params, enc_ast(n.body))
    if T == 'Block':
        locals_ = tuple(_enc_ast_local(s) for s in n.stmts)
        if not locals_:                    # BENIGN collapse: zero-local block IS its result
            return enc_ast(n.result) if n.result is not None else ('block', (), None)
        return ('block', locals_, enc_ast(n.result) if n.result is not None else None)
    if T == 'Call':
        # @apply is RD's instance-call wrapper (head='@apply', pos[0]=the callee).
        # PEG/RUST put the callee directly in the head — normalise RD to match.
        if n.head == '@apply' and n.pos:
            head = enc_ast(n.pos[0])
            pos = tuple(enc_ast(p) for p in n.pos[1:])
            named = tuple(sorted((k, enc_ast(v)) for k, v in n.named.items()))
            cl = tuple(sorted([(k, enc_ast(v)) for k, v in n.clause_expr.items()] +
                              [(k, enc_ast(v)) for k, v in n.blocks.items()]))
            return ('call', head, pos, named, cl, ('sugar', False))
        head = ('name', n.head) if isinstance(n.head, str) else enc_ast(n.head)
        pos = tuple(enc_ast(p) for p in n.pos)
        named = tuple(sorted((k, enc_ast(v)) for k, v in n.named.items()))
        # clauses: keyword-keyed (keywords are unique per call, so order is not
        # load-bearing). block-vs-expr marking is NOT yet differentiated (see NOTES).
        cl = [(k, enc_ast(v)) for k, v in n.clause_expr.items()]
        cl += [(k, enc_ast(v)) for k, v in n.blocks.items()]
        clauses = tuple(sorted(cl))
        return ('call', head, pos, named, clauses, ('sugar', bool(getattr(n, 'sugar', False))))
    # statements
    if T == 'ParamStmt':  return ('param', n.name, n.kind, enc_ast(n.domain), enc_ast(n.default))
    if T == 'PartStmt':   return ('part', n.name, enc_ast(n.expr))
    if T == 'LetStmt':    return ('let', n.name, _ann(getattr(n, 'ann', None)), enc_ast(n.expr))
    if T == 'AnchorStmt': return ('anchor', n.name, enc_ast(n.expr))
    if T == 'SurfaceStmt':return ('surface', n.name, enc_ast(n.expr))
    if T == 'JointStmt':
        return ('joint', n.name, n.jkind, enc_ast(n.of), enc_ast(n.on), enc_ast(n.to),
                enc_ast(n.by), bool(n.reversed), _enc_ast_dof(n))
    if T == 'AttachStmt':
        subj = getattr(n, 'shape', None) or getattr(n, 'subject', None)
        return ('attach', enc_ast(subj), enc_ast(n.to), enc_ast(getattr(n, 'by', None)),
                enc_ast(getattr(n, 'at', None)), enc_ast(getattr(n, 'roll', None)),
                bool(getattr(n, 'flip', False)))
    if T == 'AnimateStmt':
        return ('animate', n.name, enc_ast(getattr(n, 'domain', None)), (n.mode or ''),
                enc_ast(getattr(n, 'period', None)), enc_ast(getattr(n, 'rate', None)),
                _ease(getattr(n, 'ease', None)), n.clip)
    if T == 'SequenceStmt':
        return ('sequence', n.name, tuple(n.steps))
    if T == 'RangesetStmt':
        return ('rangeset', n.name, tuple((a.name, enc_ast(a.over), enc_ast(a.value)) for a in n.axes))
    if T == 'LoadoutStmt':
        return ('loadout', n.name, tuple((e.name, enc_ast(e.over), enc_ast(e.value)) for e in n.entries))
    if T == 'ReliefStmt':
        return ('relief', n.kind, enc_ast(n.target), enc_ast(getattr(n, 'depth', None)))
    if T == 'BreakStmt':
        return ('break', enc_ast(n.target), enc_ast(n.fracture))
    if T == 'FinishStmt':
        return ('finish', enc_ast(n.target), enc_ast(n.material), _uv(getattr(n, 'uv', None)),
                enc_ast(n.inside))
    if T == 'WhereStmt':  return ('where', enc_ast(n.expr))
    if T == 'EmitStmt':
        items = [enc_ast(x) for x in getattr(n, 'items', []) or []]
        if getattr(n, 'expr', None) is not None:
            items.append(enc_ast(n.expr))
        return ('emit', tuple(sorted(items, key=repr)))
    if T == 'FnStmt':
        params = tuple((p, _ann(s), *([enc_ast(n.defaults[p])] if p in n.defaults else []))
                       for (p, s) in (n.params or []))
        return ('fn', n.name, params, _ann(getattr(n, 'ret', None)), enc_ast(n.body))
    if T == 'ImportStmt': return ('import', n.path, n.alias or None)
    if T == 'ShapeDef':   return ('shape', n.name, tuple(enc_ast(s) for s in n.body))
    if T == 'ExprStmt':   return ('exprstmt', enc_ast(n.expr))
    return ('UNKNOWN_AST', T)


def _enc_ast_local(s):
    if isinstance(s, A.LetStmt):
        return ('let', s.name, _ann(getattr(s, 'ann', None)), enc_ast(s.expr))
    if isinstance(s, A.FnStmt):
        return enc_ast(s)
    return ('UNKNOWN_LOCAL', type(s).__name__)


def _enc_ast_dof(n):
    return ('dof', getattr(n, 'dof_name', None), getattr(n, 'dof_kind', None),
            enc_ast(getattr(n, 'dof_domain', None)), enc_ast(getattr(n, 'dof_default', None)),
            enc_ast(getattr(n, 'dof_expr', None)))


# -------- PEG (tuple tree) --------
def enc_peg(t):
    if t is None:
        return None
    tag = t[0]
    if tag == 'num':    return ('num', _numval(t[1]), _is_ratio(t[1]))
    if tag == 'name':   return ('name', t[1])
    if tag == 'str':    return ('str', t[1])
    if tag == 'sort':   return ('name', t[1])          # a bare sort word used as a value
    if tag == 'vec':    return ('vec', tuple(enc_peg(x) for x in t[1]))
    if tag == 'list':   return ('list', tuple(enc_peg(x) for x in t[1]))
    if tag == 'choice': return ('choice', tuple(enc_peg(x) for x in t[1]))
    if tag == 'range':  return ('range', enc_peg(t[1]), enc_peg(t[2]))
    if tag == 'empty':  return ('empty', t[1])
    if tag == 'bin':    return ('bin', t[1], enc_peg(t[2]), enc_peg(t[3]))
    if tag == 'pipe':   return ('pipe', enc_peg(t[1]), enc_peg(t[2]))
    if tag == 'at':     return ('at', enc_peg(t[1]), enc_peg(t[2]))
    if tag == 'unary':  return ('unary', t[1], enc_peg(t[2]))
    if tag == 'field':  return ('field', enc_peg(t[1]), t[2])
    if tag == 'subscript': return ('sub', enc_peg(t[1]), enc_peg(t[2]))
    if tag == 'closure':
        if not t[1]:                                   # paramless -> body (benign)
            return enc_peg(t[2])
        params = tuple((p, s) for (p, s) in t[1])      # PEG now carries the sort
        return ('closure', params, enc_peg(t[2]))
    if tag == 'block':
        locals_ = tuple(_enc_peg_local(x) for x in t[1])
        if not locals_:                                # zero-local -> result (benign)
            return enc_peg(t[2]) if t[2] is not None else ('block', (), None)
        return ('block', locals_, enc_peg(t[2]) if t[2] is not None else None)
    if tag in ('call', 'clause'):
        return _enc_peg_call(t)
    # statements
    if tag == 'param':  return ('param', t[1], t[2], enc_peg(t[3]), enc_peg(t[4]))
    if tag == 'part':   return ('part', t[1], enc_peg(t[2]))
    if tag == 'let':    return ('let', t[1], _peg_ann(t, 2), enc_peg(t[-1]))
    if tag == 'anchor': return ('anchor', t[1], enc_peg(t[2]))
    if tag == 'surface':return ('surface', t[1], enc_peg(t[2]))
    if tag == 'joint':
        return ('joint', t[1], t[2], enc_peg(t[3]), enc_peg(t[4]), enc_peg(t[5]),
                enc_peg(t[6]), bool(t[7]), _enc_peg_dof(t[8]))
    if tag == 'attach':
        return ('attach', enc_peg(t[1]), enc_peg(t[2]), enc_peg(t[3]),
                enc_peg(t[4]), enc_peg(t[5]), bool(t[6]))
    if tag == 'animate':
        return ('animate', t[1], enc_peg(t[2]), (t[3] or ''), enc_peg(t[4]), enc_peg(t[5]), _peg_ease(t[6]),
                t[7] if len(t) > 7 else '')
    if tag == 'sequence':
        return t
    if tag in ('rangeset', 'loadout'):
        return (tag, t[1], tuple((n, enc_peg(o), enc_peg(v)) for n, o, v in t[2]))
    if tag == 'relief':
        return ('relief', t[1], enc_peg(t[2]), enc_peg(t[3]))
    if tag == 'break':
        return ('break', enc_peg(t[1]), enc_peg(t[2]))
    if tag == 'finish':
        return ('finish', enc_peg(t[1]), enc_peg(t[2]), _uv(t[3]) if len(t) > 3 else None,
                enc_peg(t[4] if len(t) > 4 else None))
    if tag == 'where':  return ('where', enc_peg(t[1]))
    if tag == 'emit':
        x = t[1]
        if isinstance(x, tuple) and x and x[0] == 'list':
            items = [enc_peg(e) for e in x[1]]
        elif x is not None:
            items = [enc_peg(x)]
        else:
            items = []
        for extra in t[2:]:
            if extra is not None:
                items.append(enc_peg(extra))
        return ('emit', tuple(sorted(items, key=repr)))
    if tag == 'fn':
        params = tuple((*_peg_param(pe[:2]), *map(enc_peg, pe[2:])) for pe in t[2])
        ret = t[3] if len(t) > 4 else None       # PEG fn tuple: (fn, name, params[, ret], body)
        return ('fn', t[1], params, ret, enc_peg(t[-1]))
    # A file-level `name = expr` is ('def', name, expr). It is a `let` with no sort.
    if tag == 'def':    return ('let', t[1], None, enc_peg(t[-1]))
    if tag == 'import': return ('import', t[1], t[2])
    if tag == 'shape':  return ('shape', t[1], tuple(enc_peg(s) for s in t[2]))
    if tag == 'exprstmt': return ('exprstmt', enc_peg(t[1]))
    return ('UNKNOWN_PEG', tag)


def _peg_param(pe):
    # a PEG param entry may be a bare name, a 1-tuple, or (name, sort[, ...]).
    if isinstance(pe, str):
        return (pe, None)
    return (pe[0], pe[1] if len(pe) > 1 else None)


def _enc_peg_local(t):
    # let is 4-wide ('let', name, sort, expr): sort at t[2], expr LAST.
    if t[0] == 'let':   return ('let', t[1], _peg_ann(t, 2), enc_peg(t[-1]))
    if t[0] == 'fn':    return enc_peg(t)
    return ('UNKNOWN_LOCAL', t[0])


def _enc_peg_dof(t):
    if t is None:
        return None
    # ('dof', name, kind, domain, default[, expr])
    name, kind = t[1], t[2]
    dom = enc_peg(t[3]) if len(t) > 3 else None
    dflt = enc_peg(t[4]) if len(t) > 4 else None
    expr = enc_peg(t[5]) if len(t) > 5 else None
    return ('dof', name, kind, dom, dflt, expr)


def _enc_peg_call(t):
    # unwrap the clause spine outermost-first, preserving order
    node = t
    spine = []
    while node[0] == 'clause':
        _, kw, inner, operand = node
        spine.append((kw, enc_peg(operand)))
        node = inner
    # spine is outer..inner; the OUTERMOST clause is the last-applied -> keep as-is (ordered)
    if node[0] == 'call':
        _, hn, pos, named = node
        head = enc_peg(hn)
        poslist = tuple(enc_peg(p) for p in pos)
        named_c = tuple(sorted((k, enc_peg(v)) for k, v in named.items()))
    else:
        head = enc_peg(node); poslist = (); named_c = ()
    clauses_c = tuple(sorted((kw, v) for kw, v in spine))
    return ('call', head, poslist, named_c, clauses_c, ('sugar', False))


# -------- RUST (JSON) --------
def enc_rust(j):
    if j is None:
        return None
    if isinstance(j, str):
        return ('name', j)                       # bare string where a node was expected
    if not isinstance(j, dict) or len(j) != 1:
        return ('UNKNOWN_RUST', repr(j)[:40])
    tag, v = next(iter(j.items()))
    if tag == 'Num':    return ('num', _numval(v), _is_ratio(v))
    if tag == 'Name':   return ('name', v)
    if tag == 'Str':    return ('str', v)
    if tag == 'Vec':    return ('vec', tuple(enc_rust(x) for x in v))
    if tag == 'List':   return ('list', tuple(enc_rust(x) for x in v))
    if tag in ('ChoiceSet', 'Choice'): return ('choice', tuple(enc_rust(x) for x in v))
    if tag == 'Range':
        # Two distinct serde `Range` tags share this name:
        #  - Expr::Range(lo, hi)  -> a 2-element JSON array (a first-class range).
        #  - Domain::Range(expr)  -> a single nested object (the domain CONTAINER,
        #    which RD/PEG don't have as a node here) -> unwrap it transparently,
        #    exactly as ast_parity's `cx` does (`Domain::Range(e) => cx(e)`).
        if isinstance(v, list):
            return ('range', enc_rust(v[0]), enc_rust(v[1]))
        return enc_rust(v)
    if tag == 'Empty':  return ('empty', v)
    if tag == 'Bin':    return ('bin', v[0], enc_rust(v[1]), enc_rust(v[2]))
    if tag == 'Pipe':   return ('pipe', enc_rust(v[0]), enc_rust(v[1]))
    if tag == 'At':     return ('at', enc_rust(v[0]), enc_rust(v[1]))
    if tag == 'Unary':  return ('unary', v[0], enc_rust(v[1]))
    if tag == 'FieldAcc': return ('field', enc_rust(v[0]), v[1])
    if tag == 'Field':  return ('field', enc_rust(v[0]), v[1])
    if tag == 'Subscript': return ('sub', enc_rust(v[0]), enc_rust(v[1]))
    if tag == 'Closure':
        if not v['params']:                                    # paramless -> body (benign)
            return _enc_rust_block(v['body'])
        params = tuple((p[0], p[1]) for p in v['params'])      # RUST now carries the sort: [name, sort]
        return ('closure', params, _enc_rust_block(v['body']))
    if tag == 'Block':  return _enc_rust_block(v)
    if tag == 'Call':
        head = enc_rust(v['head'])
        pos = tuple(enc_rust(p) for p in v.get('pos', []))
        named = tuple(sorted((k, enc_rust(val)) for k, val in v.get('named', [])))
        return ('call', head, pos, named, (), ('sugar', False))
    if tag == 'Clause':
        # a clause wraps a head (which may itself be a Clause spine) + one arg
        inner = enc_rust(v['head'])
        clause = (v['word'], enc_rust(v['arg']))
        if inner[0] == 'call':
            return ('call', inner[1], inner[2], inner[3], tuple(sorted(inner[4] + (clause,))), inner[5])
        return ('call', inner, (), (), (clause,), ('sugar', False))
    # statements
    if tag == 'Param':
        dflt = v.get('default', v.get('rest'))
        return ('param', v['name'], v['kind'], enc_rust(v.get('domain')), enc_rust(dflt))
    if tag == 'Named':
        # RUST fuses part/anchor/surface into a tagged Named stmt
        low = {'Part': 'part', 'Anchor': 'anchor', 'Surface': 'surface'}.get(v['tag'], v['tag'].lower())
        return (low, v['name'], enc_rust(v['value']))
    if tag == 'Def':    return ('let', v['name'], None, enc_rust(v['value']))   # at file level
    if tag == 'Let':    return ('let', v['name'], _ann(v.get('ann')), enc_rust(v.get('value', v.get('expr'))))
    if tag == 'Joint':
        return ('joint', v['name'], v['kind'], enc_rust(v.get('of')), enc_rust(v.get('on')),
                enc_rust(v.get('to')), enc_rust(v.get('by')), bool(v.get('reversed')),
                _enc_rust_dof(v.get('dof')))
    if tag == 'Attach':
        return ('attach', enc_rust(v.get('subject')), enc_rust(v.get('to')), enc_rust(v.get('by')),
                enc_rust(v.get('at')), enc_rust(v.get('roll')), bool(v.get('flip')))
    if tag == 'Animate':
        return ('animate', v['name'], enc_rust(v.get('domain')), (v.get('mode') or ''),
                enc_rust(v.get('period')), enc_rust(v.get('rate')), _rust_ease(v.get('ease')),
                (v.get('clip') or {}).get('name', ''))
    if tag == 'Sequence':
        return ('sequence', v['name'], tuple(s['name'] for s in v['steps']))
    if tag == 'Rangeset':
        return ('rangeset', v['name'], tuple((a['name'], enc_rust(a['over']), enc_rust(a['value'])) for a in v['axes']))
    if tag == 'Loadout':
        return ('loadout', v['name'], tuple((e['name'], enc_rust(e['over']), enc_rust(e['value'])) for e in v['entries']))
    if tag == 'Relief':
        return ('relief', v.get('kind'), enc_rust(v.get('subject', v.get('target'))), enc_rust(v.get('depth')))
    if tag == 'Break':
        return ('break', enc_rust(v['subject']), enc_rust(v['fracture']))
    if tag == 'Finish':
        return ('finish', enc_rust(v.get('subject', v.get('target'))), enc_rust(v.get('material')),
                _uv(v.get('uv')), enc_rust(v.get('inside')))
    if tag == 'Where':  return ('where', enc_rust(v))          # the Where value IS the predicate expr
    if tag == 'Emit':
        ev = enc_rust(v)                                       # v is a List expr (or a single item)
        items = list(ev[1]) if isinstance(ev, tuple) and ev and ev[0] == 'list' else [ev]
        return ('emit', tuple(sorted(items, key=repr)))
    if tag == 'Fn':
        dflt = {p: enc_rust(e) for p, e in v.get('defaults', [])}
        params = tuple((*pair, *([dflt[pair[0]]] if pair[0] in dflt else [])) for pair in (
            (p[0], _ann(p[1])) if isinstance(p, list) else (p, None) for p in v['params']))
        return ('fn', v['name'], params, _ann(v.get('ret')), enc_rust(v['body']))
    if tag == 'Import': return ('import', v['path'], v.get('alias'))
    if tag == 'Shape':  return ('shape', v['name'], tuple(enc_rust(s) for s in v['body']))
    if tag == 'Expr' or tag == 'ExprStmt': return ('exprstmt', enc_rust(v.get('expr', v)))
    return ('UNKNOWN_RUST', tag)


def _enc_rust_block(b):
    if b is None:
        return None
    if isinstance(b, dict) and 'locals' in b:
        locals_ = tuple(_enc_rust_local(s) for s in b.get('locals', []))
        res = b.get('result')
        if not locals_:                    # zero-local -> result (benign, matches RD/PEG)
            return enc_rust(res) if res is not None else ('block', (), None)
        return ('block', locals_, enc_rust(res) if res is not None else None)
    return enc_rust(b)


def _enc_rust_local(s):
    e = enc_rust(s)
    if e and e[0] == 'let':
        return ('let', e[1], e[2], e[3])
    return e


def _enc_rust_dof(d):
    if d is None:
        return None
    e = enc_rust(d)               # a dof is a Param-shaped node
    if e and e[0] == 'param':
        return ('dof', e[1], e[2], e[3], e[4], None)
    return e


# ---- small shared helpers ----
def _numval(s):
    if isinstance(s, (int, float)):
        return round(float(s), 9)
    s = str(s)
    if s.endswith('%'):
        return round(float(s[:-1]) / 100, 9)
    return round(float(s), 9)


def _is_ratio(s):
    return isinstance(s, str) and s.endswith('%')


def _ann(a):
    return a if a else None


def _peg_ann(t, i):
    return t[i] if len(t) > i + 1 else None


def _uv(u):
    # RD stores finish uv as a bare string (often ''); PEG/RUST use None.
    if isinstance(u, str):
        return u or None
    return enc_ast(u) if isinstance(u, A.Node) else None


# ease is an expression node (a Name like `linear`, or a bezier Call) in all three.
def _ease(e):
    return enc_ast(e) if e is not None else None


def _peg_ease(e):
    return enc_peg(e) if e is not None else None


def _rust_ease(e):
    return enc_rust(e) if e is not None else None


# =========================================================================
# Diff: walk two encodings in parallel, collect leaf/shape divergences with a
# structural path. Stop descending at the first mismatch on a branch.
# =========================================================================
def diff(a, b, path=()):
    if a == b:
        return []
    if isinstance(a, tuple) and isinstance(b, tuple):
        atag = a[0] if a and isinstance(a[0], str) else None
        btag = b[0] if b and isinstance(b[0], str) else None
        if atag is not None and btag is not None and atag != btag:
            return [(path, a, b)]              # different node KIND
        if len(a) != len(b):
            return [(path, a, b)]              # different arity
        head = atag if atag is not None else '·'
        out = []
        for i, (x, y) in enumerate(zip(a, b)):
            out += diff(x, y, path + (head, i))
        return out
    return [(path, a, b)]


_STRUCT_TAGS = {
    'num', 'name', 'str', 'vec', 'list', 'choice', 'range', 'empty', 'bin', 'pipe',
    'at', 'unary', 'field', 'sub', 'closure', 'block', 'call', 'param', 'part', 'let',
    'anchor', 'surface', 'joint', 'attach', 'animate', 'relief', 'finish', 'break', 'where',
    'emit', 'fn', 'import', 'shape', 'exprstmt', 'dof',
}


def _sig(path, *_):
    """A stable STRUCTURAL signature: the nearest enclosing node KIND + the field
    index under it. Never keys on a variable/keyword name (which would scatter one
    real divergence class across dozens of per-name singletons)."""
    kind, idx = '?', (path[-1] if path else '?')
    for i in range(len(path) - 1, -1, -1):
        if isinstance(path[i], str) and path[i] in _STRUCT_TAGS:
            kind = path[i]
            idx = path[i + 1] if i + 1 < len(path) and isinstance(path[i + 1], int) else '?'
            break
    field = _FIELD.get((kind, idx)) if isinstance(idx, int) else None
    return f'{kind}/{field or f"#{idx}"}'


_FIELD = {
    ('closure', 1): 'param-sort', ('closure', 2): 'body',
    ('num', 2): 'ratio', ('num', 1): 'value',
    ('call', 5): 'clauses', ('call', 6): 'sugar', ('call', 1): 'head',
    ('joint', 2): 'jkind', ('joint', 8): 'dof',
    ('range', 1): 'repr', ('unary', 1): 'op',
    ('param', 2): 'kind', ('relief', 1): 'kind', ('attach', 6): 'flip',
}

# map a raw divergence to a catalogued class when it matches a known shape.
# ORDER MATTERS: most-specific signatures first (a Call's ('sugar',_) field and a
# range's Bin would otherwise steal broader matches).
def classify(path, a, b):
    kinds = set(p for p in path if isinstance(p, str))
    blob = repr(a) + repr(b)

    def is_kind(x, k):
        return isinstance(x, tuple) and x and x[0] == k

    # 1. spin/travel desugar: a synthesized animate, or jkind flipping spin<->hinge.
    if 'joint' in kinds or "('animate'" in blob or ("'spin'" in blob and "'hinge'" in blob):
        return 'joint/spin-desugar'
    # 2. closure param-sort — ONLY when the divergence is in the closure's PARAM
    #    slot (`closure` immediately followed by index 1), not anywhere in its body.
    if any(path[i] == 'closure' and i + 1 < len(path) and path[i + 1] == 1
           for i in range(len(path))):
        return 'closure/param-sort'
    # 3. range representation (Range node vs Bin('..') vs Range{Bin}).
    if is_kind(a, 'range') or is_kind(b, 'range') or (is_kind(a, 'bin') and a[1] == '..') \
       or (is_kind(b, 'bin') and b[1] == '..'):
        return 'range/repr'
    # 4. ratio (%) flag.
    if _sig(path, a, b) == 'num/ratio':
        return 'num/ratio'
    # 5. unary op spelling (neg vs -).
    if 'unary' in kinds and {a, b} <= {'neg', '-', '∂', 'boundary', '√', 'sqrt', '°', '◌'}:
        return 'unary/op-spelling'
    # 6. sort-annotations the frozen grammar drops (RD-only): let / fn param / fn ret.
    sig = _sig(path, a, b)
    if sig == 'let/#2':
        return 'let/ann-inference'
    if sig == 'fn/#2':
        return 'fn/param-sort'
    if sig == 'fn/#3':
        return 'fn/ret-sort'
    return sig


# =========================================================================
# Drivers
# =========================================================================
def parse_all(src):
    """Return {'RD':enc|err, 'PEG':enc|err, 'RUST':enc|err} for one source."""
    out = {}
    try:
        out['RD'] = tuple(enc_ast(s) for s in rd_parse(src))
    except Exception as ex:
        out['RD'] = ('ERR', f'{type(ex).__name__}: {ex}')
    try:
        out['PEG'] = tuple(enc_peg(s) for s in G.parse(src))
    except Exception as ex:
        out['PEG'] = ('ERR', f'{type(ex).__name__}: {ex}')
    out['RUST'] = _rust_parse(src)
    return out


def _rust_parse(src):
    binp = os.path.abspath(RUST_BIN)
    if not os.path.exists(binp):
        return ('ERR', 'rust binary missing (build aitna-cli)')
    try:
        p = subprocess.run([binp, 'parse', '--json', '/dev/stdin'], input=src,
                           capture_output=True, text=True, timeout=30)
        if p.returncode != 0 or not p.stdout.strip():
            return ('ERR', f'rust rc={p.returncode}: {(p.stderr or p.stdout).strip()[:80]}')
        data = json.loads(p.stdout)
        return tuple(enc_rust(s) for s in data)
    except Exception as ex:
        return ('ERR', f'{type(ex).__name__}: {ex}')


PAIRS = [('RD', 'PEG'), ('RD', 'RUST'), ('PEG', 'RUST')]


def run(sources):
    """sources: list of (label, src). Returns (findings, parse_errors)."""
    findings = {}      # class -> list of (label, pair, path, a, b)
    perrs = []         # (label, who, msg)
    for label, src in sources:
        enc = parse_all(src)
        for who in ('RD', 'PEG', 'RUST'):
            e = enc[who]
            if isinstance(e, tuple) and e and e[0] == 'ERR':
                perrs.append((label, who, e[1]))
        good = {k: v for k, v in enc.items() if not (isinstance(v, tuple) and v and v[0] == 'ERR')}
        for x, y in PAIRS:
            if x not in good or y not in good:
                continue
            for d in diff(good[x], good[y]):
                cls = classify(*d)
                findings.setdefault(cls, []).append((label, f'{x}!={y}', *d))
    return findings, perrs


def main():
    verbose = '-v' in sys.argv
    strict = '--strict' in sys.argv
    probes_only = '--probes-only' in sys.argv

    # A stale binary would be graded as if it were HEAD — and because RUST is only
    # one of three parsers here, its divergences would land in the ALLOW-classified
    # buckets and read as "known". Refuse it (see grammar_freeze/rust_bin.py).
    binp = os.path.abspath(RUST_BIN)
    rust_available = os.path.exists(binp)
    if rust_available:
        try:
            RB.assert_fresh(binp, 'same_source_equiv')
        except RB.StaleBinary as ex:
            print(f'same_source_equiv REFUSES to run — {ex}', file=sys.stderr)
            return 2
    else:
        # PRECONDITION SKIP, not a divergence result. Without the binary, only
        # RD-vs-PEG runs — TWO of the three parsers this tool exists to compare.
        # A missing precondition must never exit 0 (report mode) or read as a
        # pass alongside "0 novel classes" (see RESEARCH.md, "same_source_equiv
        # silently skips its RUST-side check"). Print a banner a reader cannot
        # miss, at both ends of the output, and use exit 2 — the same code
        # `rust_bin.assert_fresh` uses for a stale binary — so "the check did
        # not run" and "the check ran and found a divergence" (exit 1) are two
        # distinct signals a caller can act on differently.
        _print_rust_missing_banner(binp)

    sources = [(f'probe:{k}', v) for k, v in PROBES.items()]
    if not probes_only:
        # corpus: post-freeze source (the S4 flip) fed identically to all 3
        files = tested(sorted(glob.glob('aitna/**/*.aitna', recursive=True)))
        for f in files:
            sources.append((f'corpus:{os.path.basename(f)}', open(f).read()))

    findings, perrs = run(sources)

    print('=== same-source three-way parser divergence report ===')
    if not rust_available:
        print('  *** RUST SIDE DID NOT RUN — this is RD-vs-PEG only, not a three-way check ***')
    print(f'  sources: {len(sources)}   divergence classes: {len(findings)}   parse-errors: {len(perrs)}')
    print(f'  parsers: RD=parser_postfreeze  PEG=grammar_peg  RUST=aitna parse --json\n')

    novel = []
    for cls in sorted(findings, key=lambda c: -len(findings[c])):
        hits = findings[cls]
        known = cls in ALLOW
        tag = 'KNOWN ' if known else '**NEW**'
        print(f'  [{len(hits):4}] {tag} {cls}')
        if known:
            print(f'         {ALLOW[cls]}')
        else:
            novel.append(cls)
        if verbose or not known:
            ex = hits[0]
            print(f'         e.g. {ex[0]}  ({ex[1]})  path={ex[2]}')
            print(f'              a={_short(ex[3])}')
            print(f'              b={_short(ex[4])}')

    # A parse error means ONE parser rejects a source the others accept — a
    # parser disagreement, exactly what this gate exists to catch. Always surface
    # it (not only under --verbose) so a --strict failure is diagnosable, and fold
    # it into the gate: an uncatalogued parse divergence must fail --strict, just
    # like a novel AST-divergence class. (There is no parse-error ALLOW list; add
    # an escape hatch here if a legitimate parse divergence ever appears.)
    if perrs:
        print(f'\n  --- parse errors ({len(perrs)}) — a parser rejects a source others accept ---')
        seen = {}
        for lbl, who, msg in perrs:
            seen.setdefault((who, msg[:50]), []).append(lbl)
        for (who, msg), lbls in sorted(seen.items(), key=lambda x: -len(x[1])):
            print(f'  [{len(lbls):3}] {who}: {msg}   e.g. {lbls[0]}')

    ok = not novel and not perrs and not (strict and any(c not in ALLOW for c in findings))
    status = "CLEAN (all divergences catalogued)" if ok else "DIVERGENCE"
    if not rust_available:
        status = "INCOMPLETE — RUST SIDE DID NOT RUN"
    print(f'\n=== {status}: '
          f'{sum(len(v) for v in findings.values())} total, {len(novel)} novel class(es), '
          f'{len(perrs)} parse-error(s) ===')

    if not rust_available:
        # A missing precondition is not a passing result, in ANY mode — a report
        # run that returned 0 here is exactly the "0 novel classes reads as a
        # pass" trap this exit code exists to close. Exit 2 always: distinct from
        # 0 (CLEAN, all three parsers compared) and 1 (a real divergence, found by
        # a run that actually compared all three). Repeat the banner at the tail
        # too — the top copy scrolls off in a full corpus run (300+ sources).
        print('*** RUST SIDE DID NOT RUN — see the banner above. Exit code 2. ***', file=sys.stderr)
        return 2
    if strict:
        return 0 if (not novel and not perrs) else 1
    return 0


def _print_rust_missing_banner(binp):
    print(f'\n{"#" * 78}', file=sys.stderr)
    print('# RUST SIDE DID NOT RUN — the aitna binary is missing.', file=sys.stderr)
    print(f'#   looked for: {binp}', file=sys.stderr)
    print('# This run compared RD against PEG only — TWO of the THREE parsers this', file=sys.stderr)
    print('# tool exists to compare. It is NOT a three-way divergence check, and it', file=sys.stderr)
    print('# is NOT a passing result, no matter how "0 novel classes" reads.', file=sys.stderr)
    print('#   build the binary:  cd rust && cargo build -p aitna-cli', file=sys.stderr)
    print('#   then re-run:       PYTHONPATH=. python3 -m grammar_freeze.same_source_equiv --strict', file=sys.stderr)
    print(f'{"#" * 78}\n', file=sys.stderr)


def _short(v, n=90):
    s = repr(v)
    return s if len(s) <= n else s[:n] + '…'


if __name__ == '__main__':
    sys.exit(main())
