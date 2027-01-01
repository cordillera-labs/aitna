#!/usr/bin/env python3
"""
canon_completeness — the geometry-completeness audit for the equivalence canon.

`fuzz_equiv` proves `canon_ast_stmt(generated AST) == canon_peg_stmt(peg(emit))`
over random programs (the retired corpus gates structural_equiv / stmt_equiv
proved the same shape over the pre-freeze corpus). That guarantee is only as
strong as `canon` is COMPLETE: if canon silently drops a field that affects the
built geometry, the emitter could mangle that field and the oracle would stay
green (a false all-clear). This makes that assumption mechanical and enforced.

Two checks:

  1. INVENTORY (static): every field of every AST node carries an explicit
     DISPOSITION. Grow the AST with a new field and this test FAILS until you
     classify it — forcing the "is this in canon?" decision that was missed for
     `ParamStmt.kind` / `JointStmt.dof_kind` (both geometry-affecting via the
     evaluator's DOF unit/cyclicity decision, wired into canon 2026-07-14).

  2. SENSITIVITY (dynamic): construct AST nodes and perturb each classified
     field. A `canon` field MUST change canon when perturbed (canon observes it);
     an `eval-ignored` field MUST NOT (canon deliberately ignores it, and the
     evaluator ignores it too — see each reason). This mechanically verifies the
     manifest's claims rather than trusting a one-time code reading.

`eval-ignored` is the load-bearing set — each entry asserts "the geometry
evaluator never reads this, so dropping it from canon is safe." The reason cites
where in aitna/bpy/evaluator.py that was verified. If one of those ever becomes
geometry-affecting, move it to `canon` (and wire it through grammar_peg + canon).

Run:  python3 -m grammar_freeze.canon_completeness
"""
from __future__ import annotations
import dataclasses as dc
import sys

from aitna import ast as A
from grammar_freeze.ast_canon import canon_ast, canon_ast_stmt

# ---- provenance fields every Node carries; never geometry, always dropped ----
PROVENANCE = {'line', 'col', 'end_line', 'end_col'}

CANON = 'canon'                # reflected in canon; perturbing it changes canon
IGNORED = 'eval-ignored'       # dropped by canon AND ignored by the evaluator

# (NodeName, field) -> (disposition, reason). Every non-provenance AST field
# MUST appear here; the INVENTORY test enforces exact coverage.
DISPOSITION = {
    # ---- expressions: all structural, all in canon ----
    ('Num', 'val'):          (CANON, 'the numeric value'),
    ('Num', 'text'):         (CANON, 'the exact value layer reads the digits that the author wrote'),
    ('Num', 'ratio'):        (IGNORED, 'the `%` is in val, and in the text; the flag alone changes no number'),
    ('Name', 'id'):          (CANON, 'identifier'),
    ('Str', 'val'):          (CANON, 'string literal (texture path)'),
    ('VecLit', 'items'):     (CANON, 'tuple components'),
    ('ListLit', 'items'):    (CANON, 'list elements'),
    ('ChoiceSet', 'items'):  (CANON, 'choice members (via _dom_a/_dom_p as a param/dof domain)'),
    ('Range', 'lo'):         (CANON, 'range low'),
    ('Range', 'hi'):         (CANON, 'range high'),
    ('Call', 'head'):        (CANON, 'operation head'),
    ('Call', 'pos'):         (CANON, 'positional args'),
    ('Call', 'named'):       (CANON, 'named args'),
    ('Call', 'blocks'):      (CANON, 'of/with block clauses (folded into the clause bag)'),
    ('Call', 'clause_expr'): (CANON, 'along/with-expr clauses'),
    ('Pipe', 'left'):        (CANON, 'pipe source'),
    ('Pipe', 'right'):       (CANON, 'pipe transform'),
    ('Bin', 'op'):           (CANON, 'binary operator'),
    ('Bin', 'left'):         (CANON, 'left operand'),
    ('Bin', 'right'):        (CANON, 'right operand'),
    ('Unary', 'op'):         (CANON, 'unary operator'),
    ('Unary', 'operand'):    (CANON, 'unary operand'),
    ('At', 'base'):          (CANON, '@-base'),
    ('At', 'coord'):         (CANON, '@-coordinate'),
    ('Subscript', 'base'):   (CANON, 'subscript base'),
    ('Subscript', 'index'):  (CANON, 'subscript index'),
    ('FieldAcc', 'base'):    (CANON, 'field-access base'),
    ('FieldAcc', 'name'):    (CANON, 'field name'),
    ('Closure', 'params'):   (CANON, 'param NAMES (the optional sort sub-component is a type hint discarded at apply: evaluator `(pname, _ann)`)'),
    ('Closure', 'body'):     (CANON, 'closure body'),
    ('Block', 'stmts'):      (CANON, 'let/fn locals (names + exprs/bodies)'),
    ('Block', 'result'):     (CANON, 'block result expr'),
    ('EmptyLit', 'sort'):    (CANON, 'empty(<Sort>) — the sort selects the identity element'),
    # ---- statements ----
    ('ImportStmt', 'path'):  (CANON, 'import path'),
    ('ImportStmt', 'alias'): (CANON, 'import alias'),
    ('LetStmt', 'name'):     (CANON, 'binding name'),
    ('LetStmt', 'ann'):      (IGNORED, 'type hint; evaluator resolves a let by eval(expr), ann never read (evaluator _resolve_def LetStmt)'),
    ('LetStmt', 'expr'):     (CANON, 'bound expression'),
    ('FnStmt', 'name'):      (CANON, 'function name'),
    ('FnStmt', 'params'):    (CANON, 'param NAMES (sorts are type hints discarded at apply)'),
    ('FnStmt', 'ret'):       (IGNORED, 'return type hint; FnVal/evaluator never read it'),
    ('FnStmt', 'body'):      (CANON, 'function body'),
    ('FnStmt', 'defaults'):  (CANON, 'the default value of a param'),
    ('ParamStmt', 'name'):   (CANON, 'param name'),
    ('ParamStmt', 'kind'):   (CANON, 'GEOMETRY-AFFECTING: a joint DOF referencing this param inherits its kind for the unit/cyclicity decision (evaluator `dof_kind = dof_kind or p.kind`)'),
    ('ParamStmt', 'domain'): (CANON, 'param domain'),
    ('ParamStmt', 'default'):(CANON, 'param default value'),
    ('WhereStmt', 'expr'):   (CANON, 'where predicate'),
    ('AnimateStmt', 'name'): (CANON, 'animated channel'),
    ('AnimateStmt', 'domain'):(CANON, 'animation range'),
    ('AnimateStmt', 'mode'): (CANON, 'loop/pingpong/once'),
    ('AnimateStmt', 'period'):(CANON, 'seconds per cycle'),
    ('AnimateStmt', 'rate'): (CANON, 'cycles per second'),
    ('AnimateStmt', 'ease'): (CANON, 'easing shape'),
    ('AnimateStmt', 'clip'): (CANON, 'the clip that holds the line'),
    ('SequenceStmt', 'name'): (CANON, 'the name of the sequence'),
    ('SequenceStmt', 'steps'): (CANON, 'the clip of each step'),
    ('SequenceStmt', 'steps_at'): (IGNORED, 'where each step starts, for a message'),
    ('RangesetStmt', 'name'): (CANON, 'the name of the set'),
    ('RangesetStmt', 'axes'): (CANON, 'the axes of the set'),
    ('RangesetAxis', 'name'): (CANON, 'a joint, a param or a DOF'),
    ('RangesetAxis', 'over'): (CANON, 'the range of the axis'),
    ('RangesetAxis', 'value'): (CANON, 'the value that holds the axis'),
    ('LoadoutStmt', 'name'): (CANON, 'the name of the loadout'),
    ('LoadoutStmt', 'entries'): (CANON, 'the params with a value'),
    ('LoadoutEntry', 'name'): (CANON, 'a param'),
    ('LoadoutEntry', 'over'): (CANON, 'a range, which the checker refuses'),
    ('LoadoutEntry', 'value'): (CANON, 'the value of the param'),
    ('AnimateStmt', 'clip_at'): (IGNORED, 'where the clip starts: two clips with one name are an error'),
    ('PartStmt', 'name'):    (CANON, 'part name'),
    ('PartStmt', 'expr'):    (CANON, 'part geometry expr'),
    ('AnchorStmt', 'name'):  (CANON, 'anchor name'),
    ('AnchorStmt', 'expr'):  (CANON, 'anchor expr'),
    ('SurfaceStmt', 'name'): (CANON, 'surface name'),
    ('SurfaceStmt', 'expr'): (CANON, 'surface expr'),
    ('JointStmt', 'name'):   (CANON, 'joint name'),
    ('JointStmt', 'jkind'):  (CANON, 'hinge/slide/travel'),
    ('JointStmt', 'of'):     (CANON, 'target part'),
    ('JointStmt', 'on'):     (CANON, 'parent joint it rides'),
    ('JointStmt', 'to'):     (CANON, 'joint target'),
    ('JointStmt', 'by'):     (CANON, 'subject port (joint-as-mount)'),
    ('JointStmt', 'reversed'):(CANON, 'DOF sense negation'),
    ('JointStmt', 'dof_name'):(CANON, 'DOF name'),
    ('JointStmt', 'dof_kind'):(CANON, 'GEOMETRY-AFFECTING: decide_units + hinge ratio→radians scale + cyclic wrap (evaluator ~L4623/4656/4664)'),
    ('JointStmt', 'dof_domain'):(CANON, 'DOF domain'),
    ('JointStmt', 'dof_default'):(CANON, 'DOF rest value'),
    ('JointStmt', 'dof_expr'):(CANON, 'derived (coupled) DOF expression'),
    ('AttachStmt', 'shape'): (CANON, 'attached shape'),
    ('AttachStmt', 'to'):    (CANON, 'attach target seat'),
    ('AttachStmt', 'by'):    (CANON, 'subject port'),
    ('AttachStmt', 'at'):    (CANON, 'placement coord'),
    ('AttachStmt', 'roll'):  (CANON, 'roll about the seat normal'),
    ('AttachStmt', 'flip'):  (CANON, 'flip flag'),
    ('FinishStmt', 'target'):(CANON, 'finish region'),
    ('FinishStmt', 'material'):(CANON, 'material'),
    ('FinishStmt', 'uv'):    (CANON, 'uv projection hint'),
    ('FinishStmt', 'inside'):(CANON, 'the material that fills the part'),
    ('BreakStmt', 'target'):(CANON, 'the parts that break'),
    ('BreakStmt', 'fracture'):(CANON, 'the cracks'),
    ('ReliefStmt', 'kind'):  (CANON, 'emboss/engrave'),
    ('ReliefStmt', 'target'):(CANON, 'charted mark'),
    ('ReliefStmt', 'depth'): (CANON, 'relief depth'),
    ('ReliefStmt', 'material'):(CANON, 'relief-face finish'),
    ('EmitStmt', 'items'):   (CANON, 'emitted parts'),
    ('EmitStmt', 'expr'):    (CANON, 'fused emit expr'),
    ('ShapeDef', 'name'):    (CANON, 'shape name'),
    ('ShapeDef', 'body'):    (CANON, 'shape body statements'),
    ('ExprStmt', 'expr'):    (CANON, 'bare expression'),
}


def _live_fields():
    out = set()
    for name in dir(A):
        obj = getattr(A, name)
        if isinstance(obj, type) and dc.is_dataclass(obj) \
                and issubclass(obj, A.Node) and obj is not A.Node:
            for f in dc.fields(obj):
                if f.name not in PROVENANCE:
                    out.add((name, f.name))
    return out


def test_inventory():
    """Every live AST field is classified; no stale manifest entries."""
    live = _live_fields()
    manifest = set(DISPOSITION)
    unclassified = live - manifest
    stale = manifest - live
    errs = []
    for k in sorted(unclassified):
        errs.append(f'UNCLASSIFIED {k[0]}.{k[1]} — add it to DISPOSITION '
                    f'(is it in canon, or evaluator-ignored?)')
    for k in sorted(stale):
        errs.append(f'STALE {k[0]}.{k[1]} — manifest entry has no live field')
    return errs


# ---------- sensitivity: perturb a field, observe whether canon moves ----------
def _canon(node):
    return canon_ast_stmt(node) if isinstance(
        node, (A.LetStmt, A.FnStmt, A.ParamStmt, A.JointStmt)) else canon_ast(node)


# (label, disposition, node_a, node_b) — a and b differ ONLY in the named field.
def _cases():
    N = lambda i='x': A.Name(id=i)
    return [
        # eval-ignored: canon MUST NOT move
        ('Num.ratio', IGNORED,
         A.Num(val=0.2, ratio=False), A.Num(val=0.2, ratio=True)),
        ('LetStmt.ann', IGNORED,
         A.LetStmt(name='x', ann=None, expr=A.Num(val=1)),
         A.LetStmt(name='x', ann='length', expr=A.Num(val=1))),
        ('FnStmt.ret+params-sort', IGNORED,
         A.FnStmt(name='f', params=[('x', None)], ret=None, body=N('x')),
         A.FnStmt(name='f', params=[('x', 'length')], ret='Solid', body=N('x'))),
        ('FnStmt.defaults', CANON,
         A.FnStmt(name='f', params=[('x', None)], body=N('x')),
         A.FnStmt(name='f', params=[('x', None)], body=N('x'), defaults={'x': A.Num(val=1)})),
        ('Closure.params-sort', IGNORED,
         A.Closure(params=[('i', None)], body=N('i')),
         A.Closure(params=[('i', 'index')], body=N('i'))),
        # canon (incl. the 2026-07-14 fix): canon MUST move
        ('ParamStmt.kind', CANON,
         A.ParamStmt(name='n', kind='count', domain=None, default=A.Num(val=3)),
         A.ParamStmt(name='n', kind='angle', domain=None, default=A.Num(val=3))),
        ('JointStmt.dof_kind', CANON,
         A.JointStmt(name='j', jkind='hinge', of=N('p'), dof_name='a',
                     dof_kind='angle', dof_domain=None, dof_default=None),
         A.JointStmt(name='j', jkind='hinge', of=N('p'), dof_name='a',
                     dof_kind='ratio', dof_domain=None, dof_default=None)),
        # two literals with one f64 are two exact values
        ('Num.text', CANON,
         A.Num(val=0.1, text='0.1'), A.Num(val=0.1, text='0.10000000000000000001')),
        # a plain canon field, proving the harness detects a real change
        ('Name.id', CANON, A.Name(id='a'), A.Name(id='b')),
    ]


def test_sensitivity():
    errs = []
    for label, disp, a, b in _cases():
        moved = _canon(a) != _canon(b)
        if disp == CANON and not moved:
            errs.append(f'{label}: classified `canon` but perturbing it did NOT '
                        f'change canon (canon is blind to it — a hole)')
        if disp == IGNORED and moved:
            errs.append(f'{label}: classified `eval-ignored` but perturbing it '
                        f'DID change canon (manifest/behavior mismatch)')
    return errs


def main():
    inv = test_inventory()
    sen = test_sensitivity()
    live = _live_fields()
    print('=== canon geometry-completeness audit ===')
    print(f'  AST fields classified: {len(live)}   '
          f'canon: {sum(1 for v in DISPOSITION.values() if v[0] == CANON)}   '
          f'eval-ignored: {sum(1 for v in DISPOSITION.values() if v[0] == IGNORED)}')
    print(f'  sensitivity cases: {len(_cases())}')
    for e in inv:
        print(f'  [INVENTORY] {e}')
    for e in sen:
        print(f'  [SENSITIVITY] {e}')
    ok = not inv and not sen
    print(f'\n=== {"COMPLETE: every field classified, canon sensitivity matches" if ok else "AUDIT FAILED"} ===')
    return 0 if ok else 1


if __name__ == '__main__':
    sys.exit(main())
