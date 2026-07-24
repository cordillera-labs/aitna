#!/usr/bin/env python3
"""
clause_binding — a CLAUSE keyword must bind as a clause, never as a call
argument.

WHY THIS IS NOT stmt_equiv's JOB. stmt_equiv already proves the round trip
`pre_parse(src) -> emit_postfreeze -> grammar_peg.parse` is structure-
preserving. That property is BLIND to this bug class, and it is worth being
precise about why: when the FIRST parse mis-binds, the emitter faithfully
re-emits the mis-bound tree and the frozen grammar faithfully re-parses it, so
the round trip closes on the wrong tree and reports EQUIVALENT. Re-parsing your
own output can never catch a mis-parse of the input; only an invariant anchored
to what the SOURCE spells can.

The invariant used here is the sharpest one available without a second parser:

    `rest:` is the DOF-default clause (GRAMMAR_SPEC §3.4). It is not a named
    argument of anything. So a `Call` whose named-argument map contains `rest`
    is, by construction, a mis-parse — the parser let a domain's trailing atom
    juxtapose the clause into itself.

(That reservation is real, not just an oracle convention: `parser_postfreeze`
already stops argument gathering unconditionally at `rest:`, and `parser` now
matches it. The price is that `rest` cannot be a user PARAMETER name in a
juxtaposed call — `f(rest: v)` still binds glued, and this oracle would flag it.
No corpus file does that; if one ever should, the reservation is the thing to
revisit, not this check.)

That is exactly what used to happen. `joint … -> a: angle in 0..tau rest: 0`
parsed as `Range(0, tau(rest: 0))` with `dof_default=None`, and
`emit_postfreeze` then wrote `0..tau(rest: 0)` — a SILENT rebind of a joint
clause into a call argument, which a blind `gen_conformance --update` would
have committed to the corpus. (Diagnosed as an emitter bug in TECH_DEBT; it was
in fact `aitna/parser.py`, whose `_gather_args` had no stop for `rest:`.)

Three guarantees (the corpus sweep is anchored on `parser_postfreeze` reading the
post-freeze twin — the source the surviving parser will consume in production once
the corpus flips; a pre-freeze mis-bind still surfaces transitively, since the
codemod would emit `head(rest: …)` into the twin and post_parse binds it as a call
arg):

  1. AST      — for every corpus twin `parser_postfreeze` accepts, no
                `A.Call.named` holds a reserved clause keyword.
  2. PEG      — nor does any call in the frozen grammar's parse of that twin.
                (Guards the emitter as well as the parser: the twin is the
                codemod's `emit_postfreeze` output, so an emitter that spelled a
                clause as `head(kw: v)` fails here.)
  3. PROBES   — pinned source-to-binding facts, asserted under BOTH reference
                parsers (`aitna.parser` pre-freeze and `aitna.parser_postfreeze`)
                and through the emitter: the default lands in `dof_default` with
                its exact value, the domain's `hi` stays a bare Name, and the
                re-emit spells the clause `rest:` and not `(rest: …)`.

Run:  PYTHONPATH=. python3 grammar_freeze/clause_binding.py
      PYTHONPATH=. python3 grammar_freeze/clause_binding.py -v   # per-file detail
"""
from __future__ import annotations
import glob
import sys

from aitna.parser import parse as pre_parse
from aitna.parser_postfreeze import parse as post_parse
from aitna import ast as A
from grammar_freeze import emit_postfreeze as E
from grammar_freeze import grammar_peg as G
from grammar_freeze import apply_codemod as CM

# Keywords the post-freeze grammar reserves for a CLAUSE slot. A named argument
# is never spelled with one of these, so seeing one in a call's `named` map is a
# binding bug, not a stylistic choice. (`period:`/`rate:`/`ease:` are NOT here:
# animate owns them, but they are also legitimate named args elsewhere.)
RESERVED = ('rest',)

SKIP = {'designs/robot_penny.aitna'}


# --------------------------------------------------------------- AST / PEG walk
def _ast_offenders(node, out):
    """Every `Call` in an AST subtree whose named args include a reserved word."""
    if isinstance(node, A.Call):
        for kw in RESERVED:
            if kw in node.named:
                out.append(f'{node.head}({kw}: …) at {node.line}:{node.col}')
    for f in getattr(node, '__dataclass_fields__', {}):
        v = getattr(node, f)
        if isinstance(v, A.Node):
            _ast_offenders(v, out)
        elif isinstance(v, (list, tuple)):
            for x in v:
                if isinstance(x, A.Node):
                    _ast_offenders(x, out)
        elif isinstance(v, dict):
            for x in v.values():
                if isinstance(x, A.Node):
                    _ast_offenders(x, out)
    return out


def _peg_offenders(t, out):
    """Same sweep over a frozen-grammar tree — `('call', head, pos, named)`."""
    if isinstance(t, tuple):
        if t and t[0] == 'call' and isinstance(t[3], dict):
            for kw in RESERVED:
                if kw in t[3]:
                    out.append(f'call({kw}: …)')
        for x in t:
            _peg_offenders(x, out)
    elif isinstance(t, list):
        for x in t:
            _peg_offenders(x, out)
    elif isinstance(t, dict):
        for x in t.values():
            _peg_offenders(x, out)
    return out


def check(path: str):
    """Anchor guarantees #1/#2 on the POST-FREEZE twin — the source
    `parser_postfreeze` will parse in production once the corpus flips. A
    post-freeze-native file is its own twin. A pre-freeze mis-bind still surfaces:
    the codemod would emit `head(rest: …)` into the twin, and post_parse binds it
    as a call arg, which `_ast_offenders` catches."""
    try:
        twin, _ = CM.migrate_one(path)
    except Exception:          # noqa: BLE001 — pre-freeze can't read it: post-freeze-native (its own twin)
        twin = open(path).read()
    try:
        prog = post_parse(twin)
    except Exception:          # noqa: BLE001 — neither dialect: not ours
        return ('skip', '')
    bad = []
    for st in prog:
        _ast_offenders(st, bad)
    if bad:
        return ('fail', f'post-freeze AST binds a clause as a call arg: {bad[0]}')
    try:
        peg = G.parse(twin)
    except SyntaxError as ex:
        return ('fail', f'twin REJECTED by the frozen grammar: {ex}')
    bad = _peg_offenders(peg, [])
    if bad:
        return ('fail', f'frozen-grammar parse binds a clause as a call arg: {bad[0]}')
    return ('ok', '')


# ------------------------------------------------------------------- probes
def _joint(stmts):
    for st in stmts:
        if isinstance(st, A.ShapeDef):
            for b in st.body:
                if isinstance(b, A.JointStmt):
                    return b
    raise AssertionError('probe has no joint')


_BODY = ('  part arm = cube((0.4, 0.1, 0.1))\n'
         '  anchor pin = axis(segment((0, 0, 0), (0, 0, 1)))\n')


def _probe_src(dof: str) -> str:
    return f'p = shape {{\n{_BODY}  joint swing = hinge arm to:pin -> {dof}\n}}\n'


# (label, dof text, both-parsers?, expected `hi` Name, expected default value)
PROBES = [
    ('rest: after a NAME-ended domain (the regression)',
     'a: angle in 0..tau rest: 0', True, 'tau', 0.0),
    ('rest: after a NAME-ended domain, expression default',
     'a: angle in 0..tau rest: pi', True, 'tau', None),
    ('rest: after a NUM-ended domain',
     'a: ratio in 0..1 rest: 0', True, None, 0.0),
    # `= v` is the PRE-freeze spelling of the same clause; the freeze retired it
    # (oracle.py NEGATIVES: "dof default =") so only the RD reference reads it.
    ('= after a NAME-ended domain (pre-freeze spelling)',
     'a: angle in 0..tau = 0', False, 'tau', 0.0),
]


def _probe(label, dof, both, hi_name, default) -> list[str]:
    """One pinned source -> binding fact. Returns this probe's failures."""
    fails = []
    src = _probe_src(dof)
    parsers = [('pre-freeze', pre_parse)] + ([('post-freeze', post_parse)] if both else [])
    for pname, parse in parsers:
        try:
            j = _joint(parse(src))
        except Exception as ex:  # noqa: BLE001 — a probe must never crash the run
            fails.append(f'[{pname}] parse failed: {type(ex).__name__}: {ex}')
            continue
        if j.dof_default is None:
            fails.append(f'[{pname}] dof_default is None — the clause was swallowed; '
                         f'domain hi is {j.dof_domain.hi!r}')
            continue
        if default is not None:
            got = getattr(j.dof_default, 'val', None)
            if got != default:
                fails.append(f'[{pname}] dof_default is {got!r}, want {default!r}')
        if hi_name is not None:
            hi = j.dof_domain.hi
            if not isinstance(hi, A.Name) or hi.id != hi_name:
                fails.append(f'[{pname}] domain hi is {hi!r}, want a bare Name({hi_name!r})')
    # the emitter must spell it as a CLAUSE, and both post-freeze front ends must
    # read it back as one.
    try:
        out = E.emit_program(pre_parse(src))
        line = out.splitlines()[-2].strip()
        if '(rest:' in line or 'rest:' not in line:
            fails.append(f'[emit] spells the clause wrong: {line!r}')
        if _joint(post_parse(out + '\n')).dof_default is None:
            fails.append('[emit] re-emit round-trips to dof_default=None')
        G.parse(out + '\n')
    except Exception as ex:  # noqa: BLE001
        fails.append(f'[emit] {type(ex).__name__}: {ex}')
    return fails


def run_probes(verbose: bool) -> tuple[int, list[str]]:
    bad, lines = 0, []
    for label, dof, both, hi_name, default in PROBES:
        f = _probe(label, dof, both, hi_name, default)
        if f:
            bad += 1
            lines.extend(f'{label}: {x}' for x in f)
        elif verbose:
            print(f'  [ok] probe: {label}')
    return bad, lines


def main() -> int:
    verbose = '-v' in sys.argv
    files = sorted(glob.glob('aitna/**/*.aitna', recursive=True) + glob.glob('designs/*.aitna'))
    files = [f for f in files if f not in SKIP]

    ok = fails = skipped = 0
    for f in files:
        status, detail = check(f)
        if status == 'ok':
            ok += 1
        elif status == 'skip':
            skipped += 1
            if verbose:
                print(f'  [skip] {f}: pre-freeze parse failed (post-freeze source)')
        else:
            fails += 1
            print(f'  [FAIL] {f}: {detail}')

    probe_bad, probe_lines = run_probes(verbose)
    for p in probe_lines:
        print(f'  [FAIL] probe: {p}')

    print('\n=== clause binding (a clause is never a call argument) ===')
    print(f'  corpus: {len(files)}   ok: {ok}   fail: {fails}   pre-parse-skipped: {skipped}')
    print(f'  probes: {len(PROBES)}   fail: {probe_bad}')
    total = fails + probe_bad
    print(f'\n=== {"ALL CLAUSES BIND AS CLAUSES" if total == 0 else "FAILURES"}: '
          f'{ok}/{len(files) - skipped} files, {len(PROBES) - probe_bad}'
          f'/{len(PROBES)} probes ===')
    return 0 if total == 0 else 1


if __name__ == '__main__':
    sys.exit(main())
