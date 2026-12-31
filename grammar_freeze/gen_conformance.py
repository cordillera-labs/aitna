#!/usr/bin/env python3
"""
gen_conformance — freeze the corpus + the reference token-PEG's verdicts as
committed fixtures for the Rust port's conformance suite.

Since the S4 corpus flip the corpus IS post-freeze, so this is no longer a twin
PRODUCER (the old shape was `pre-freeze parse -> emit_postfreeze -> write`): for
every test program (`corpus.tested`: not the models of the gallery) it copies the source VERBATIM to
`rust/aitna-core/tests/corpus/<slug>` and records the frozen-grammar
(`grammar_peg`) accept/reject verdict in a `MANIFEST` of `<slug> <ACCEPT|REJECT>`
lines. Plus the oracle's NEGATIVES (must reject) and BOUNDARY-accept cases
(permissive parse). The Rust conformance test (`tests/conformance.rs`) parses
each and asserts identical accept/reject — so the Rust parser is pinned to the
Python reference without needing Python at test time.

OWNERSHIP (two generators share this directory — the boundary is load-bearing):
  * this script owns `<OUT_DIR>/*.aitna` and `<OUT_DIR>/MANIFEST`;
  * `gen_sem.py` owns the expectation manifests beside them — `SEM_EXPECT`,
    `W_EXPECT`, `I_EXPECT`. This script must never touch those: deleting them
    silently required a `gen_sem` re-run that nothing prompted for.
    (`I_EXPECT` replaced the old `IMOUNT_EXPECT`/`IUNUSED_EXPECT` pair when the
    I-tier gate was widened from 2 codes to all 20.)

A DRY RUN BY DEFAULT. A committed fixture is a contract (CONTRIBUTING: "the
golden files are contracts, not fixtures"), so a plain run writes NOTHING — it
reports what it would change and exits, which makes it a guaranteed no-op diff:
  * fixtures whose source DIFFERS from the committed copy;
  * fixtures that do not exist yet;
  * a MANIFEST that differs from the committed one (itemised: rows added,
    removed, or whose verdict flipped);
  * twins on disk with no MANIFEST row;
  * orphans (a twin whose source is gone).
Pass `--update` to apply the writes and `--prune` to delete the orphans, once
you have read the lists and believe them.

THE BUCKETS OVERLAP ON PURPOSE — each list is complete on its own, and a fixture
that qualifies for two appears in both. (Historically "unregistered" was computed
only in the branch that preserved a non-regenerable post-freeze twin, which
under-reported the count 28 vs the real 38 and hid exactly the load-bearing
layer probes; all 38 were registered at the S4 flip and the bucket is now
computed from the directory listing against the COMMITTED manifest.) A row still
only ever changes under `--update`: registering a twin widens the
`conformance`/`sem_parity`/`gen_ast` sweeps and needs `gen_sem.py` re-run for
its expectation rows — a deliberate coverage change, never a side effect.

Run from the repo root:  PYTHONPATH=. python3 grammar_freeze/gen_conformance.py
"""
from __future__ import annotations
import glob
import os
import sys

from grammar_freeze import grammar_peg as G
from grammar_freeze import corpus as programs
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
    caller opted in — so a blind run can't launder an unreviewed source change
    into the fixtures, and a plain run is a guaranteed no-op diff.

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

    # The rows already committed (the itemised MANIFEST diff below reports
    # against these; registering a twin expands the `conformance`/`sem_parity`/
    # `gen_ast` sweeps, which needs matching `SEM_EXPECT`/`W_EXPECT` rows — a
    # deliberate coverage change, never a side effect of regenerating).
    manifest_path = os.path.join(OUT_DIR, 'MANIFEST')
    prior: dict[str, str] = {}
    if os.path.exists(manifest_path):
        for line in open(manifest_path):
            parts = line.split()
            if len(parts) == 2:
                prior[parts[0]] = parts[1]

    manifest: list[tuple[str, str]] = []
    written: set[str] = set()
    # twins that exist on disk but have no COMMITTED manifest row. Computed at
    # the END from `before` vs `prior` — see the module docstring ("THE BUCKETS
    # OVERLAP ON PURPOSE").
    unregistered: list[str] = []
    drifted: list[str] = []
    created: list[str] = []

    # `aitna/environments/` is too large for the gates (its README)
    files = programs.tested(sorted(f for f in glob.glob('aitna/**/*.aitna', recursive=True)
                                   if not f.startswith('aitna/environments/')), everything=False)
    for path in files:
        name = slug(path)
        src = open(path).read()  # the corpus IS post-freeze: the twin is the source
        on_disk = write_fixture(name, src, update, drifted, created)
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

    # Itemise the MANIFEST diff. "differs" alone is unfalsifiable — an added row
    # widens a sweep, a flipped verdict is a grammar change, and the two must not
    # read the same in a report.
    now = dict(manifest)
    rows_added = sorted(set(now) - set(prior))
    rows_removed = sorted(set(prior) - set(now))
    rows_flipped = sorted(n for n in set(now) & set(prior) if now[n] != prior[n])

    # UNREGISTERED, computed over the whole directory rather than one code path:
    # every twin ON DISK with no COMMITTED manifest row. `before` is the listing
    # taken at entry, so this is independent of which code path handled the twin.
    unregistered = sorted(before - set(prior))
    # Of those, the ones a plain `--update` would silently REGISTER (the loop
    # above minted them a row). That widens conformance/sem_parity/gen_ast
    # without the matching EXPECT rows.
    would_register = [n for n in unregistered if n in now]

    acc = sum(1 for _, v in manifest if v == 'ACCEPT')
    rej = sum(1 for _, v in manifest if v == 'REJECT')
    print(f'wrote {len(manifest)} fixtures to {OUT_DIR}  ({acc} ACCEPT, {rej} REJECT)')

    if created:
        verb = 'WROTE' if update else 'NOT written (re-run with --update)'
        print(f'{len(created)} new fixture(s) — {verb}:')
        for name in sorted(created):
            print('  ', name)

    if manifest_drift:
        print('MANIFEST differs from the committed one — '
              + ('REWROTE it.' if update else 'KEPT it (re-run with --update to accept).')
              + f'  (+{len(rows_added)} row(s), -{len(rows_removed)}, '
                f'{len(rows_flipped)} verdict flip(s))')
        for name in rows_added:
            print(f'   + {name} {now[name]}   [WIDENS the sweep — needs gen_sem.py]')
        for name in rows_removed:
            print(f'   - {name} {prior[name]}   [NARROWS the sweep]')
        for name in rows_flipped:
            print(f'   ~ {name}  {prior[name]} -> {now[name]}   '
                  f'[GRAMMAR CHANGE — review before accepting]')

    if unregistered:
        print(f'{len(unregistered)} twin(s) exist on disk but have NO MANIFEST row, so '
              f'`conformance.rs`/`sem_parity.rs`/`gen_ast` never see them. Registering '
              f'them is a deliberate coverage change (they will also need '
              f'SEM_EXPECT/W_EXPECT/I_EXPECT rows) — left alone:')
        for name in unregistered:
            print(f'   {name}')
        if would_register:
            print(f'   ^ {len(would_register)} of the above would be REGISTERED by a '
                  f'plain `--update`, silently widening the sem-parity sweep. Run '
                  f'`gen_sem.py` in the same change if you accept that.')

    if drifted:
        verb = 'REWROTE' if update else 'KEPT (re-run with --update to accept)'
        print(f'{len(drifted)} fixture(s) differ from their corpus source '
              f'— {verb}.  NOTE: this list OVERLAPS the unregistered one '
              f'above; a twin can be both, and neither list suppresses the other:')
        for name in sorted(drifted):
            mark = '  [also UNREGISTERED]' if name in unregistered else ''
            print(f'   {name}{mark}')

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
    # a check that finds a difference is red, so that CI can run it
    stale = created or drifted or manifest_drift or (orphans and not prune)
    return 1 if stale and not update else 0


if __name__ == '__main__':
    raise SystemExit(main())
