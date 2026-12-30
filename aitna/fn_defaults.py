"""The default values of the params of a `fn` (op-sem §16.1).

    fn walnut(trunk: Frame = along_x): Material = …
    finish shelf with: walnut                      # each param has its default
    finish leg with: walnut(trunk: along_z)

One pass over the AST, after the picks (`picks.py`) and before the checker and the evaluator.

- A call that leaves out params with a default calls a VARIANT of the `fn`. The variant stands
  beside the `fn`, so it has the same scope. Its params are the given ones, and a `let` in its
  body holds each default: `fn walnut‹›() = { let trunk = along_x  result … }`. Thus a default
  reads the names of the `fn` and not the names of the caller, and it can read each param of its
  own `fn`, in any order. That is the rule for the param of a shape.
- A bare name of a `fn` whose params all have a default is the call with no arguments. A `fn`
  with no params is one of these.
- A bare name stays the function at the right side of a pipe: `x |> f` is `f(x)`.

The name of a variant holds the indexes of the given params. `picks.plain` removes the mark, so no
message and no id has it. The Rust twin is `fn_defaults.rs`.
"""
from __future__ import annotations

import copy
from typing import Dict, List, Optional

from . import ast as A
from . import easing
from . import level
from . import modules as _modules
from .picks import _binds, _free, kind_of

# `f @ center`, `strut(box, t)`, `corner: round`: in these places a name is a word
_AT_WORDS = {"center", "centre", "centroid", "axis"}
_KEY_WORDS = {"corner", "cap", "ends", "facing", "pattern", "front", "back", "dist", "yaw", "made",
              "decode", "filter", "axis"}
_HEAD_WORDS = {"pattern", "strut", "texture", "fracture"}


def is_variant(name: str) -> bool:
    return name.endswith("›")


def needed(st: A.FnStmt) -> List[str]:
    """The params with no default."""
    return [p for p, _ in st.params if p not in st.defaults]


def reads(st: A.FnStmt) -> Dict[str, List[str]]:
    """For each param with a default: the other params with a default that it reads."""
    own = {p for p, _ in st.params} & set(st.defaults)
    return {p: sorted(_free(st.defaults[p]) & own) for p, _ in st.params if p in own}


def in_order(st: A.FnStmt, names) -> Optional[List[str]]:
    """`names` with each default after the defaults that it reads. None for a circle."""
    edges, out = reads(st), []
    todo = [p for p, _ in st.params if p in names]
    while todo:
        ready = [p for p in todo if not (set(edges[p]) & set(todo))]
        if not ready:
            return None
        out += ready
        todo = [p for p in todo if p not in ready]
    return out


def circle(st: A.FnStmt) -> List[str]:
    """The first circle of defaults that read each other, in their order; else empty."""
    edges = reads(st)
    for start in edges:
        way, seen = [start], {start}
        while True:
            step = next((p for p in edges[way[-1]] if p == start or p not in seen), None)
            if step == start:
                return way
            if step is None:
                way.pop()
                if not way:
                    break
                continue
            seen.add(step)
            way.append(step)
    return []


def _variant(st: A.FnStmt, given) -> A.FnStmt:
    new = copy.copy(st)
    new.name = _name(st, given)
    new.params = [st.params[i] for i in given]
    left = [p for i, (p, _) in enumerate(st.params) if i not in given]
    order = in_order(st, left) or left
    new.defaults = {}
    lets = [A.LetStmt(e.line, e.col, name=p, expr=e, end_line=e.end_line, end_col=e.end_col)
            for p in order for e in [st.defaults[p]]]
    if not lets:
        return new
    b, params = st.body, {p for p, _ in st.params}
    if isinstance(b, A.Block) and not (_binds(b.stmts) & params):
        new.body = copy.copy(b)
        new.body.stmts = lets + b.stmts
    else:
        new.body = A.Block(b.line, b.col, stmts=lets, result=b, end_line=b.end_line,
                           end_col=b.end_col)
    return new


def _name(st, given) -> str:
    return f"{st.name}‹{','.join(map(str, given))}›"


class _Frame:
    """The names that one scope declares. `fns` holds the `fn`s among them."""

    def __init__(self, names, stmts=()):
        self.fns = {s.name: s for s in stmts if isinstance(s, A.FnStmt)}
        self.names = set(names) | set(self.fns)
        self.wanted: Dict[str, Dict[str, tuple]] = {}

    def want(self, st, given) -> str:
        name = _name(st, given)
        self.wanted.setdefault(st.name, {})[name] = given
        return name

    def close(self, stmts):
        """`stmts` with the variants, each one after its `fn`. Of two `fn`s with one name
        (E-BIND) a call reads the last one, so its variants come from that one alone."""
        out, last = [], {s.name: s for s in stmts if isinstance(s, A.FnStmt)}
        for s in stmts:
            out.append(s)
            if isinstance(s, A.FnStmt) and last[s.name] is s:
                out += [_variant(s, g) for g in self.wanted.get(s.name, {}).values()]
        return out


class _File:
    def __init__(self, nodes, mod=None):
        self.nodes, self.mod = nodes, mod
        self.imports: Dict[str, "_File"] = {}
        self.new = None             # the elaborated module
        self.top = _Frame([getattr(n, "name", None) for n in nodes], nodes)


class _Expand:
    def __init__(self, file: _File):
        self.file, self.frames = file, [file.top]

    # ---- names
    def find(self, name):
        """`(frame, fn)` of the `fn` that `name` stands for, or None."""
        for f in reversed(self.frames):
            if name in f.names:
                return (f, f.fns[name]) if name in f.fns else None
        return None

    def member(self, e):
        """The same for `alias.f`."""
        if not (isinstance(e, A.FieldAcc) and isinstance(e.base, A.Name)):
            return None
        alias = e.base.id
        if alias not in self.file.imports or any(alias in f.names for f in self.frames[1:]):
            return None
        top = self.file.imports[alias].top
        return (top, top.fns[e.name]) if e.name in top.fns else None

    @staticmethod
    def called(hit, npos, named):
        """The name of the variant that a call needs, or None when the call is as it is: it
        gives each param, or the checker refuses it."""
        if hit is None:
            return None
        frame, st = hit
        names = [p for p, _ in st.params]
        if npos > len(names) or any(k not in names or names.index(k) < npos for k in named):
            return None
        given = tuple(i for i, p in enumerate(names) if i < npos or p in named)
        left = [p for i, p in enumerate(names) if i not in given]
        if not left or any(p not in st.defaults for p in left):
            return None
        return frame.want(st, given)

    def bare(self, e):
        """A name where a value is wanted: the call with no arguments."""
        hit = self.find(e.id) if isinstance(e, A.Name) else self.member(e)
        if hit is None or needed(hit[1]):
            return None
        return self.call(self.applied(e), 0)

    @staticmethod
    def applied(e):
        """The call with no arguments of a name."""
        at = dict(line=e.line, col=e.col, end_line=e.end_line, end_col=e.end_col)
        return A.Call(head=e.id, **at) if isinstance(e, A.Name) \
            else A.Call(head="@apply", pos=[e], **at)

    # ---- the walk
    def inner(self, names, stmts, walk):
        self.frames.append(_Frame(names, stmts))
        try:
            return walk(self.frames[-1])
        finally:
            self.frames.pop()

    def go(self, n):
        if isinstance(n, (A.Name, A.FieldAcc)):
            got = self.bare(n)
            if got is not None:
                return got
        elif isinstance(n, A.Call):
            return self.call(n, 0)
        elif isinstance(n, A.Pipe):
            new = copy.copy(n)
            new.left, r = self.go(n.left), n.right
            if isinstance(r, A.Call):
                new.right = self.call(r, 1)
            elif isinstance(r, A.Name):
                name = self.called(self.find(r.id), 1, ())
                if name is not None:
                    new.right = copy.copy(r)
                    new.right.id = name
            elif isinstance(r, A.FieldAcc) and self.member(r):
                new.right = self.call(self.applied(r), 1)
            else:
                new.right = self.go(r)
            return new
        elif isinstance(n, A.At) and isinstance(n.coord, A.Name) and n.coord.id in _AT_WORDS:
            new = copy.copy(n)
            new.base = self.go(n.base)
            return new
        elif isinstance(n, A.Closure):
            return self.inner([p for p, _ in n.params], (), lambda f: self.kids(n))
        elif isinstance(n, A.Block):
            def block(f):
                new = self.kids(n)
                new.stmts = f.close(new.stmts)
                return new
            return self.inner(_binds(n.stmts), n.stmts, block)
        elif isinstance(n, A.FnStmt):
            return self.inner([p for p, _ in n.params], (), lambda f: self.kids(n))
        elif isinstance(n, A.AnimateStmt):
            word = isinstance(n.ease, A.Name) and n.ease.id in easing.FAMILIES
            return self.kids(n, ("ease",) if word else ())
        elif isinstance(n, (A.AttachStmt, A.JointStmt)):
            keep = ("shape",) if isinstance(n, A.AttachStmt) else ("of", "on")
            return self.kids(n, [k for k in keep if isinstance(getattr(n, k), A.Name)]
                             + (["by"] if isinstance(n.by, A.Name) else []))
        elif isinstance(n, (A.FinishStmt, A.ReliefStmt)):
            return self.kids(n, ["target"] if isinstance(n.target, A.Name) else [])
        elif isinstance(n, A.EmitStmt) or kind_of(n):
            return n                # a pick keeps the text of its options
        return self.kids(n)

    def call(self, n, more):
        """A call, with `more` operands from a pipe."""
        words = [k for k, v in n.named.items() if isinstance(v, A.Name)
                 and (k in _KEY_WORDS or k == "ease" and v.id in easing.FAMILIES)]
        new = self.kids(n, ("pos", "named"))
        if n.head == "@apply" and n.pos:
            name = self.called(self.member(n.pos[0]), len(n.pos) - 1 + more, n.named)
            head = n.pos[0]
            if name is not None:
                head = copy.copy(head)
                head.name = name
            new.pos = [head] + [self.go(x) for x in n.pos[1:]]
        else:
            first = 1 if n.head in _HEAD_WORDS and n.pos and isinstance(n.pos[0], A.Name) else 0
            new.pos = n.pos[:first] + [self.go(x) for x in n.pos[first:]]
            new.head = self.called(self.find(n.head), len(n.pos) + more, n.named) or n.head
        new.named = {k: v if k in words else self.go(v) for k, v in n.named.items()}
        return new

    def kids(self, n, keep=()):
        new = copy.copy(n)
        for mark in ("in_plane", "open_path"):      # `level.mark` writes them again
            new.__dict__.pop(mark, None)
        for f in n.__dataclass_fields__:
            v = getattr(n, f)
            if f in keep:
                continue
            if isinstance(v, A.Node):
                setattr(new, f, self.go(v))
            elif isinstance(v, list):
                setattr(new, f, [self.go(x) if isinstance(x, A.Node) else x for x in v])
            elif isinstance(v, dict):
                setattr(new, f, {k: self.go(x) if isinstance(x, A.Node) else x
                                 for k, x in v.items()})
        return new

    # ---- the statements of a file
    def shape(self, sd, seed=()):
        names = {getattr(s, "name", None) for s in sd.body}
        names |= {s.dof_name for s in sd.body if isinstance(s, A.JointStmt)}

        def body(f):
            new = copy.copy(sd)
            new.body = [self.go(s) for s in sd.body]
            for fn, given in seed:
                f.want(f.fns[fn], given)
            new.body = f.close(new.body)
            return new
        return self.inner(names, sd.body, body)

    def program(self, nodes, seeds):
        return [self.shape(n, seeds.get(n.name, ())) if isinstance(n, A.ShapeDef)
                else n if isinstance(n, A.ImportStmt) else self.go(n) for n in nodes]


def _reads_fn(files) -> bool:
    """Is there something to do? A `fn` with a default, or a name of a `fn` that is no call."""
    fns = set()

    def walk(n):
        if isinstance(n, A.FnStmt):
            if n.defaults:
                return True
        if isinstance(n, A.Name):
            return n.id in fns
        if isinstance(n, A.FieldAcc):
            return n.name in fns or walk(n.base)
        kids = n.pos[1:] if isinstance(n, A.Call) and n.head == "@apply" else None
        for f in n.__dataclass_fields__:
            v = kids if f == "pos" and kids is not None else getattr(n, f)
            for x in v if isinstance(v, list) else v.values() if isinstance(v, dict) else (v,):
                if isinstance(x, A.Node) and walk(x):
                    return True
        return False

    def declared(n):
        for x in n if isinstance(n, list) else [n]:
            if isinstance(x, A.FnStmt):
                fns.add(x.name)
            for f in x.__dataclass_fields__ if isinstance(x, A.Node) else ():
                v = getattr(x, f)
                for y in v if isinstance(v, list) else v.values() if isinstance(v, dict) else (v,):
                    if isinstance(y, A.Node):
                        declared(y)

    for f in files:
        declared(f.nodes)
    return bool(fns) and any(walk(n) for f in files for n in f.nodes)


def _files(nodes, base_dir, cache) -> List[_File]:
    """The program and each file that it imports, each importer before the files that it
    imports. An import that fails stays as it is: the checker reports it."""
    order, seen = [], {}

    def visit(f, child):
        for st in f.nodes:
            if isinstance(st, A.ImportStmt):
                m = child(st)
                if m is None:
                    continue
                if id(m) not in seen:
                    seen[id(m)] = _File(m.nodes, m)
                    visit(seen[id(m)], lambda s, m=m: m.imports.get(_modules.alias_of(s)))
                f.imports[_modules.alias_of(st)] = seen[id(m)]
        order.append(f)

    def top(st):
        if getattr(st, "_module", None) is None and base_dir is None:
            return None
        try:
            return _modules.load_import(st, base_dir, cache, [])
        except _modules.ImportFailure:
            return None

    visit(_File(nodes), top)
    return order[::-1]


def _bound(f: _File, nodes):
    """`nodes` with each import bound to its elaborated module."""
    out = []
    for n in nodes:
        child = f.imports.get(_modules.alias_of(n)) if isinstance(n, A.ImportStmt) else None
        if child is not None:
            n = copy.copy(n)
            n._module = child.new
        out.append(n)
    return level.mark(out)


def expand_all(roots, values, base_dir=None, cache=None):
    """`(roots, values)` elaborated. The `roots` are one program with other options of its
    picks, so they share the imports. `values` holds `(shape, expression)`, an expression in the
    scope of that shape."""
    files = _files(roots[0], base_dir, {} if cache is None else cache)
    probe = files + [_File(r) for r in roots[1:]] + [
        _File([A.ExprStmt(expr=e) for _s, e in values if e is not None])]
    if not _reads_fn(probe):
        return roots, values
    tops, seeds, said = [], {}, []
    shapes = {n.name: n for n in roots[0] if isinstance(n, A.ShapeDef)}
    file_seed = {}
    walk = _Expand(files[0])
    for shape, e in values:
        sd = shapes.get(shape)
        if e is None or sd is None:
            said.append((shape, e))
            continue
        frame = _Frame([getattr(s, "name", None) for s in sd.body], sd.body)
        walk.frames.append(frame)
        said.append((shape, walk.go(e)))
        walk.frames.pop()
        seeds.setdefault(shape, []).extend(
            (fn, g) for fn, ws in frame.wanted.items() for g in ws.values())
    file_seed = files[0].top.wanted
    for r in roots:
        f = _File(r)
        f.imports = files[0].imports
        f.top.wanted = {k: dict(v) for k, v in file_seed.items()}
        tops.append((f, _Expand(f).program(r, seeds)))
    done = []
    for f in files[1:]:
        done.append((f, _Expand(f).program(f.nodes, {})))
    for f, nodes in reversed(done):
        m = _modules.Module(f.mod.path, _bound(f, f.top.close(nodes)))
        m.pick_file = f.mod.pick_file
        m.imports = {a: c.new for a, c in f.imports.items()}
        f.new = m
    return [_bound(f, f.top.close(nodes)) for f, nodes in tops], said


def expand(nodes, base_dir=None, cache=None):
    """The program that a build reads."""
    return expand_all([nodes], [], base_dir, cache)[0][0]
