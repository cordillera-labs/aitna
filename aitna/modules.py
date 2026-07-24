"""Module resolution for Aitna `import` statements.

    import "rel/path" as p     ->   p.tank   (qualified member access)

Resolution: `rel/path` is resolved relative to the IMPORTING file's directory,
with a `.aitna` extension appended if absent. The loaded file's TOP-LEVEL
bindings (`let` / `fn` / `shape`) are its EXPORTS; nested imports are NOT
re-exported (no transitive leakage — a module's surface is exactly what it
declares). Missing files and import cycles are hard errors.

This layer is pure (parse + filesystem only, no bpy / no checking), so both the
checker and the bpy evaluator share one resolver and one cycle-detection
policy. The checker layers type-capture on top; the evaluator layers value
evaluation on top.
"""
from __future__ import annotations
from contextlib import contextmanager
import os
import threading
from typing import Dict, List, Optional

from . import ast as A
from .parser import ParseError
from .parse_any import parse  # migration bridge: post-freeze-first, pre-freeze fallback
from .lexer import LexError


class ImportFailure(Exception):
    """Raised when an import cannot be resolved (missing file, cycle, parse).

    Carries source position of the offending `import` statement so the checker
    can attach an E-IMPORT diagnostic at the right line."""
    def __init__(self, msg: str, line: int = 0, col: int = 0):
        super().__init__(msg)
        self.msg = msg
        self.line = line
        self.col = col


# names that may appear at file (module) top level and form the export surface
EXPORTABLE = (A.LetStmt, A.FnStmt, A.ShapeDef)
_TLS = threading.local()


def _active_overlays() -> Dict[str, str]:
    return getattr(_TLS, "source_overlays", {}) or {}


@contextmanager
def source_overlays(root: str, overlays: Optional[Dict[str, str]] = None):
    prev = _active_overlays()
    mapped: Dict[str, str] = {}
    if overlays:
        base = os.path.abspath(root or os.getcwd())
        for rel, src in overlays.items():
            if not isinstance(rel, str) or not isinstance(src, str):
                continue
            mapped[os.path.normpath(os.path.join(base, rel))] = src
    _TLS.source_overlays = mapped
    try:
        yield
    finally:
        _TLS.source_overlays = prev


def _active_root() -> Optional[str]:
    return getattr(_TLS, "import_root", None)


@contextmanager
def import_root(root: Optional[str]):
    """Confine import resolution to `root`: any import that resolves to a path
    outside `root` raises ImportFailure. This is the SINGLE enforcement point for
    import scope — a hosted/multi-tenant server wraps each request in it so a
    program can only import within its own workspace (no `../../etc/passwd`
    traversal). Off by default (local dev resolves anywhere). Because every import
    path is formed by `resolve_path`, confinement cannot be widened by a stray
    filesystem call elsewhere; see test_import_guard.py."""
    prev = getattr(_TLS, "import_root", None)
    _TLS.import_root = os.path.abspath(root) if root else None
    try:
        yield
    finally:
        _TLS.import_root = prev


def _confine(path: str) -> str:
    root = _active_root()
    if root is not None:
        try:
            inside = os.path.commonpath([root, path]) == root
        except ValueError:                       # different drive / relative mix
            inside = False
        if not inside:
            raise ImportFailure(
                f"import resolves outside the import root: {path!r} not under {root!r}")
    return path


def resolve_path(spec: str, base_dir: str) -> str:
    """Map an import spec + importing-file directory to an absolute .aitna path.
    THE single import-path choke point (all import resolution funnels here, so
    confinement and any future resolver policy live in one place).

    Quotes (if the lexer kept them) are stripped; a missing extension is added;
    a relative spec is taken relative to `base_dir`. Under an active `import_root`
    an escaping path raises ImportFailure."""
    p = spec.strip().strip('"').strip("'")
    if not p.endswith(".aitna"):
        p += ".aitna"
    if not os.path.isabs(p):
        p = os.path.join(base_dir or os.getcwd(), p)
    return _confine(os.path.normpath(os.path.abspath(p)))


def alias_of(st: A.ImportStmt) -> str:
    """The local name an import is bound under: explicit `as x`, else the path
    stem (`import "lib/parts"` -> `parts`)."""
    if st.alias:
        return st.alias
    stem = st.path.strip().strip('"').strip("'").rstrip("/").split("/")[-1]
    return stem[:-6] if stem.endswith(".aitna") else stem


class Module:
    """A parsed file plus its resolved import edges.

    `nodes`   — top-level AST of the file.
    `exports` — {member-name: AST node} for the file's own top-level let/fn/shape.
    `imports` — {alias: Module} for this file's own (already-resolved) imports.
    """
    def __init__(self, path: str, nodes: List[A.Node]):
        self.path = path
        self.nodes = nodes
        self.exports: Dict[str, A.Node] = {
            st.name: st for st in nodes if isinstance(st, EXPORTABLE)
        }
        self.imports: Dict[str, "Module"] = {}


def load(path: str,
         cache: Optional[Dict[str, Module]] = None,
         stack: Optional[List[str]] = None,
         _at: Optional[A.ImportStmt] = None) -> Module:
    """Parse `path` (absolute) and recursively resolve its imports.

    `cache` memoises by absolute path (a diamond import loads once). `stack`
    is the active resolution chain for cycle detection. `_at` is the import
    statement that triggered this load (for error positioning)."""
    cache = cache if cache is not None else {}
    stack = stack if stack is not None else []
    pos = (_at.line, _at.col) if _at is not None else (0, 0)

    if path in stack:
        chain = " -> ".join(os.path.basename(p) for p in stack + [path])
        raise ImportFailure(f"import cycle: {chain}", *pos)
    if path in cache:
        return cache[path]
    overlays = _active_overlays()
    src = overlays.get(path)
    if src is None and not os.path.isfile(path):
        raise ImportFailure(f"cannot find imported file '{path}'", *pos)

    try:
        if src is None:
            with open(path) as f:
                src = f.read()
        nodes = parse(src)
    except (ParseError, LexError) as ex:
        raise ImportFailure(
            f"imported file '{os.path.basename(path)}' failed to parse: "
            f"{getattr(ex, 'msg', str(ex))}", *pos)

    mod = Module(path, nodes)
    cache[path] = mod
    stack.append(path)
    try:
        base = os.path.dirname(path)
        for st in nodes:
            if isinstance(st, A.ImportStmt):
                child = load(resolve_path(st.path, base), cache, stack, st)
                mod.imports[alias_of(st)] = child
    finally:
        stack.pop()
    return mod
