"""Import-resolution choke-point guard.

The invariant: ALL import resolution funnels through `modules.resolve_path`
(path forming) and `modules.load` (the one file read at modules.py's `open`).
Nothing else may read an imported file, and — under an active `import_root` —
nothing may resolve outside it. This keeps import scope a single, enforceable
policy the way a hosted/multi-tenant server needs it: a stray `open()` for
imports elsewhere, or a `../../etc/passwd` traversal, would each trip a test here.

Guards:
  1. overlay coverage never falls through to disk (the IDE/hosted in-memory path);
  2. the ONLY code that opens an imported `.aitna` is modules.py (choke point);
  3. `import_root` rejects escaping imports at the single resolve_path seam.

Run:  python3 -m aitna.test_import_guard
"""
from __future__ import annotations
import builtins
import inspect
import os
import sys
import tempfile

from . import modules
from .modules import resolve_path, import_root, ImportFailure
from .checker import check_text

_fails = 0


def _check(name, cond, detail=""):
    global _fails
    if cond:
        print(f"  ok    {name}")
    else:
        _fails += 1
        print(f"  FAIL  {name}  {detail}")


LIB_SRC = "bar = cyl(0.1, 0.2)\n"
MAIN_SRC = 'import "lib" as lib\nfoo = shape {\n  part p = lib.bar\n}\n'


class _open_spy:
    """Record every `.aitna` file opened and the source file of the caller."""
    def __init__(self):
        self.opens = []          # (path, caller_filename)
        self._real = builtins.open

    def __enter__(self):
        real = self._real
        rec = self.opens

        def spy(path, *a, **k):
            if isinstance(path, str) and path.endswith(".aitna"):
                caller = inspect.stack()[1].filename
                rec.append((path, caller))
            return real(path, *a, **k)
        builtins.open = spy
        return self

    def __exit__(self, *exc):
        builtins.open = self._real


def test_overlay_never_hits_disk():
    """With imports fully covered by source_overlays, resolution must not open
    any .aitna from disk (the in-memory path the IDE / hosted server rely on)."""
    with tempfile.TemporaryDirectory() as tmp:
        # NOTE: lib.aitna is NOT written to disk — only provided as an overlay.
        with _open_spy() as spy, modules.source_overlays(tmp, {"lib.aitna": LIB_SRC}):
            r = check_text(MAIN_SRC, name="main.aitna", base_dir=tmp)
        _check("overlay: import checks valid", r.valid,
               f"unexpected errors: {[d.code for d in r.errors]}")
        _check("overlay: zero .aitna disk opens", not spy.opens,
               f"fell through to disk: {spy.opens}")


def test_only_modules_opens_imports():
    """With a real on-disk import, the ONLY code that opens the imported .aitna
    is modules.py — the single choke point. A leak elsewhere would show a
    different caller here."""
    with tempfile.TemporaryDirectory() as tmp:
        with open(os.path.join(tmp, "lib.aitna"), "w") as f:
            f.write(LIB_SRC)
        with _open_spy() as spy:
            r = check_text(MAIN_SRC, name="main.aitna", base_dir=tmp)
        _check("disk: import checks valid", r.valid,
               f"unexpected errors: {[d.code for d in r.errors]}")
        _check("disk: the import was actually read from disk", len(spy.opens) >= 1,
               "no .aitna opened — fixture did not exercise the resolver")
        bad = [(p, c) for p, c in spy.opens if os.path.basename(c) != "modules.py"]
        _check("disk: every imported-file open comes from modules.py", not bad,
               f"leak — non-choke-point opener(s): {bad}")


def test_import_root_confines():
    """The single resolve_path seam rejects imports that escape an active root,
    and still resolves imports within it."""
    with tempfile.TemporaryDirectory() as tmp:
        root = os.path.realpath(tmp)
        with import_root(root):
            p = resolve_path("sub/part", root)
            _check("confine: within-root import resolves",
                   os.path.commonpath([root, p]) == root and p.endswith("part.aitna"),
                   f"resolved to {p}")
            escaped = False
            try:
                resolve_path("../evil", root)            # ".." from root → outside root
            except ImportFailure:
                escaped = True
            _check("confine: escaping import raises ImportFailure", escaped,
                   "traversal above the import root was NOT rejected")
        # off by default: same escaping spec resolves fine with no active root
        try:
            resolve_path("../evil", root)
            unconfined_ok = True
        except ImportFailure:
            unconfined_ok = False
        _check("confine: off by default (local dev unaffected)", unconfined_ok,
               "resolution rejected with no active import_root")


def test_std_library():
    """The Rust crate holds the library of today, and both kernels hold the same cases."""
    from grammar_freeze import gen_std
    _check("std: the copies in the Rust crate are current", not gen_std.stale(),
           f"run grammar_freeze/gen_std.py: {gen_std.stale()}")
    _check("std: no entry changed its look (aitna/golden/std_samples.json)", not gen_std.look_moved(),
           f"a deliberate change needs gen_std.py --update-samples: {gen_std.look_moved()}")
    for name, src in modules.std_library().items():
        r = check_text(src, name, base_dir=modules.STD_ROOT)
        _check(f"std: `{name}` passes the checker", r.valid, r.report())


def main(argv=None):
    global _fails
    _fails = 0
    test_overlay_never_hits_disk()
    test_only_modules_opens_imports()
    test_import_root_confines()
    test_std_library()
    print(f"import guard: {'ALL PASS' if not _fails else f'{_fails} FAILED'}")
    return 1 if _fails else 0


if __name__ == "__main__":
    sys.exit(main())
