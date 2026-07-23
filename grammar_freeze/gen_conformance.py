#!/usr/bin/env python3
"""
gen_conformance — freeze the reference token-PEG's post-freeze corpus + verdicts
as committed fixtures for the Rust port's conformance suite.

For every committed corpus `.aitna` file:
    pre-freeze parse (aitna.parser) -> re-emit post-freeze WITH comments
    (emit_postfreeze) -> record the frozen-grammar (grammar_peg) accept/reject
    verdict.

Plus the oracle's NEGATIVES (must reject) and BOUNDARY-accept cases (permissive
parse). Writes each post-freeze program to `rust/aitna-core/tests/corpus/<slug>`
and a `MANIFEST` of `<slug> <ACCEPT|REJECT>` lines. The Rust conformance test
(`tests/conformance.rs`) parses each and asserts identical accept/reject — so the
Rust parser is pinned to the Python reference without needing Python at test time.

OWNERSHIP (two generators share this directory — the boundary is load-bearing):
  * this script owns `<OUT_DIR>/*.aitna` and `<OUT_DIR>/MANIFEST`;
  * `gen_sem.py` owns the expectation manifests beside them — `SEM_EXPECT`,
    `W_EXPECT`, `I_EXPECT`. This script must never touch those: deleting them
    silently required a `gen_sem` re-run that nothing prompted for.
    (`I_EXPECT` replaced the old `IMOUNT_EXPECT`/`IUNUSED_EXPECT` pair when the
    I-tier gate was widened from 2 codes to all 20.)

A source the PRE-freeze reference cannot parse (a probe authored in post-freeze
`#`-comment syntax — 28 of them today) has its twin PRESERVED, not deleted: the
twin is already post-freeze text and is what the differential actually consumes.
It carries its EXISTING MANIFEST row forward; a twin with no row is REPORTED,
not registered, because registering one widens the `conformance`/`sem_parity`/
`gen_ast` sweeps and needs `gen_sem.py` re-run for its expectation rows. That is
a deliberate coverage change — see DEFERRED.md, "Registering the 28 unregistered
corpus twins".

A DRY RUN BY DEFAULT. A committed fixture is a contract (CONTRIBUTING: "the
golden files are contracts, not fixtures"), so a plain run writes NOTHING — it
reports what it would change and exits, which makes it a guaranteed no-op diff:
  * fixtures whose regenerated text DIFFERS from the committed one;
  * fixtures that do not exist yet;
  * a MANIFEST that differs from the committed one;
  * twins on disk with no MANIFEST row;
  * orphans (a twin whose source is gone).
Pass `--update` to apply the writes and `--prune` to delete the orphans, once
you have read the lists and believe them.

That default is not paranoia. It caught a real semantic corruption: the
pre-freeze reference parser juxtaposed a joint's DOF clause into its domain
(`0..tau rest: 0` → `0..tau(rest: 0)`, rebinding `rest:` as a call argument),
and the emitter faithfully re-emitted the mis-bound tree, so a blind
regeneration would have committed the wrong meaning to `joint_probe`'s twin.
FIXED in `aitna/parser.py` (`_gather_args` stops at `rest:`; `_dof_default`
reads both spellings) and pinned by `grammar_freeze/clause_binding.py`. The
remaining drift is semantically inert (formatting + evolved sources), so
`--update` is now a normal reviewed-diff operation — still deliberate, never a
reflex.

Run from the repo root:  PYTHONPATH=. python3 grammar_freeze/gen_conformance.py
"""
from __future__ import annotations
import glob
import os
import sys

from aitna.parser import parse as pre_parse
from grammar_freeze import emit_postfreeze as E
from grammar_freeze import grammar_peg as G
from grammar_freeze.oracle import NEGATIVES, BOUNDARY

OUT_DIR = os.path.join('rust', 'aitna-core', 'tests', 'corpus')


def verdict(src: str) -> str:
    try:
        G.parse(src)
        return 'ACCEPT'
    except SyntaxError:
        return 'REJECT'


def slug(path: str) -> str:
    # aitna/eval/programs/foo.aitna -> eval__programs__foo.aitna
    rel = path
    if rel.startswith('aitna/'):
        rel = rel[len('aitna/'):]
    return rel.replace('/', '__')


def write_fixture(name: str, text: str, update: bool,
                  drifted: list[str], created: list[str]) -> str:
    """Write a fixture — but only under `--update`. Without it this reports.

    An UNCHANGED fixture is left alone either way. A CHANGED one is recorded in
    `drifted`, a MISSING one in `created`, and neither is touched unless the
    caller opted in — so a blind run can't launder an emitter regression into
    the corpus, and a plain run is a guaranteed no-op diff.

    Returns the text now ON DISK — the OLD text when we declined to overwrite —
    so the caller's MANIFEST verdict describes the file that is actually there
    rather than one we chose not to write."""
    path = os.path.join(OUT_DIR, name)
    if os.path.exists(path):
        old = open(path).read()
        if old == text:
            return text
        drifted.append(name)
        if not update:
            return old
    else:
        created.append(name)
        if not update:
            return text
    open(path, 'w').write(text)
    return text


def main(argv: list[str] | None = None) -> int:
    argv = sys.argv[1:] if argv is None else argv
    prune = '--prune' in argv
    update = '--update' in argv
    os.makedirs(OUT_DIR, exist_ok=True)

    # Everything this script owns and could regenerate. NOTE the `*.aitna` glob:
    # the `*_EXPECT` manifests share this directory but are hand-maintained, and
    # a bare `*` here would silently destroy them.
    before = {os.path.basename(p) for p in glob.glob(os.path.join(OUT_DIR, '*.aitna'))}

    # The rows already committed. A preserved twin carries its EXISTING row
    # forward rather than minting a new one: registering a twin expands the
    # `conformance`/`sem_parity`/`gen_ast` sweeps, which needs matching
    # `SEM_EXPECT`/`W_EXPECT` rows — a deliberate coverage change, never a side
    # effect of regenerating.
    manifest_path = os.path.join(OUT_DIR, 'MANIFEST')
    prior: dict[str, str] = {}
    if os.path.exists(manifest_path):
        for line in open(manifest_path):
            parts = line.split()
            if len(parts) == 2:
                prior[parts[0]] = parts[1]

    manifest: list[tuple[str, str]] = []
    written: set[str] = set()
    preserved: list[str] = []
    unregistered: list[str] = []
    skipped: list[str] = []
    drifted: list[str] = []
    created: list[str] = []

    files = sorted(glob.glob('aitna/**/*.aitna', recursive=True))
    for path in files:
        name = slug(path)
        src = open(path).read()
        try:
            prog = pre_parse(src)
            emitted = E.emit_program_with_comments(prog, src)
        except Exception as e:  # noqa: BLE001 — see the preserve branch below
            twin = os.path.join(OUT_DIR, name)
            if os.path.exists(twin):
                # The source is POST-freeze (a `#`-commented probe), so the
                # pre-freeze reference can't read it and the twin cannot be
                # regenerated. The twin is already post-freeze text — keep it.
                # Deleting here is what used to eat 27 committed probes per run.
                preserved.append(f'{path}: {type(e).__name__}')
                written.add(name)
                if name in prior:
                    manifest.append((name, prior[name]))
                else:
                    # On disk but never registered: invisible to `conformance.rs`
                    # and `gen_ast`. Report it — registering it here would silently
                    # widen the sem-parity sweep without its EXPECT rows.
                    unregistered.append(name)
            else:
                skipped.append(f'{path}: {type(e).__name__}: {e}')
            continue
        on_disk = write_fixture(name, emitted, update, drifted, created)
        manifest.append((name, verdict(on_disk)))
        written.add(name)

    # synthetic negatives (must reject) + boundary accepts (permissive parse)
    for i, (_label, src) in enumerate(NEGATIVES):
        name = f'_neg_{i:02d}.aitna'
        on_disk = write_fixture(name, src + '\n', update, drifted, created)
        manifest.append((name, verdict(on_disk)))
        written.add(name)
    for i, (_label, src, _code) in enumerate(BOUNDARY):
        name = f'_boundary_{i:02d}.aitna'
        on_disk = write_fixture(name, src + '\n', update, drifted, created)
        manifest.append((name, verdict(on_disk)))
        written.add(name)

    manifest.sort()
    manifest_text = ''.join(f'{name} {v}\n' for name, v in manifest)
    manifest_drift = (not os.path.exists(manifest_path)
                      or open(manifest_path).read() != manifest_text)
    if manifest_drift and update:
        open(manifest_path, 'w').write(manifest_text)

    acc = sum(1 for _, v in manifest if v == 'ACCEPT')
    rej = sum(1 for _, v in manifest if v == 'REJECT')
    print(f'wrote {len(manifest)} fixtures to {OUT_DIR}  ({acc} ACCEPT, {rej} REJECT)')
    if preserved:
        print(f'preserved {len(preserved)} existing twin(s) — source is post-freeze, '
              f'not regenerable by the pre-freeze reference:')
        for s in preserved:
            print('  ', s)
    if skipped:
        print(f'skipped {len(skipped)} (pre-parse/emit failed, no committed twin):')
        for s in skipped:
            print('  ', s)

    if created:
        verb = 'WROTE' if update else 'NOT written (re-run with --update)'
        print(f'{len(created)} new fixture(s) — {verb}:')
        for name in sorted(created):
            print('  ', name)

    if manifest_drift:
        print('MANIFEST differs from the committed one — '
              + ('REWROTE it.' if update else 'KEPT it (re-run with --update to accept).'))

    if unregistered:
        print(f'{len(unregistered)} twin(s) exist on disk but have NO MANIFEST row, so '
              f'`conformance.rs`/`gen_ast` never see them. Registering them is a '
              f'deliberate coverage change (they will also need SEM_EXPECT/W_EXPECT '
              f'rows) — left alone:')
        for name in sorted(unregistered):
            print('  ', name)

    if drifted:
        verb = 'REWROTE' if update else 'KEPT (re-run with --update to accept)'
        print(f'{len(drifted)} fixture(s) differ from what the emitter now '
              f'produces — {verb}:')
        for name in sorted(drifted):
            print('  ', name)

    orphans = sorted(before - written)
    if orphans:
        if prune:
            for name in orphans:
                os.remove(os.path.join(OUT_DIR, name))
            print(f'pruned {len(orphans)} orphaned fixture(s) (--prune):')
        else:
            print(f'{len(orphans)} orphaned fixture(s) have no source and were KEPT '
                  f'(re-run with --prune to delete):')
        for name in orphans:
            print('  ', name)
    return 0


if __name__ == '__main__':
    raise SystemExit(main())
