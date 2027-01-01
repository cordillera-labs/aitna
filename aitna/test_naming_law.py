"""The naming law: to give an expression a name does not change the result.

    python3 -m aitna.test_naming_law                  # the Python kernel, one sample
    python3 -m aitna.test_naming_law --rust           # the Rust kernel (AITNA_RUST_BIN)
    python3 -m aitna.test_naming_law [--rust] --full  # every site, both scopes
    … --seed=N      replay a sample           … --asset=NAME  only these assets

The test takes each asset of the corpus and makes a MUTANT of its text. It
moves argument expressions into a fresh `let`, and it puts the value of a `let`
that has one reader back where that reader names it. Then ONE kernel checks and
compiles both programs, and the test compares the two results. The law needs no
second kernel, so it also finds a fault that both kernels have. A Python/Rust
differential does not find a spelling that no asset uses (`axis(rail)`,
RESEARCH.md 2026-12-28).

What it compares: the codes of the checker errors, and the whole asset IR (parts
and geometry, anchors, joints, edges, drivers, finishes, skips). `PROVENANCE`
lists the fields that it does not compare.

A mutant changes many sites at once. When it fails, the test halves the set of
sites until one site is left, and reports that site.

`HOLDS` keeps the minimal pair of each defect that is fixed, and pairs that no
corpus site makes: two hops, a `let` in a block, a file-level `let`, a binder that
has the name of a param. Two tables hold the sites where the law does not hold:

  SYNTAX  the language needs syntax at the site, and says so (a checker error,
          or a rule in `spec/`).
  KNOWN   a defect, recorded in AUTHORING_ISSUES.md.

Each row has a minimal pair of programs. The test runs each pair on each run. A
row whose kernel no longer fails is STALE and fails the test, so a fix must
delete its row. A kernel that the row does not name must pass the pair.
"""
from __future__ import annotations

import concurrent.futures
import contextlib
import glob
import io
import json
import os
import random
import re
import shutil
import subprocess
import sys
import tempfile
import time
from dataclasses import dataclass
from typing import Callable, Optional

from . import ast as A
from . import ir as IR
from . import picks
from . import vocab
from . import test_order
from .checker import check_text
from .lexer_postfreeze import lex
from .parser_postfreeze import Parser
from .rewrite import _walk

REPO = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
GLOBS = ("aitna/eval/programs/**/*.aitna", "aitna/gallery/**/*.aitna",
         "aitna/assets/lib/**/*.aitna")
# More than 1 s for one compile in the Python kernel. `--full` takes them.
SLOW = ("stamp_seal", "dist_mark_probe", "control_pedestal")
FRESH = "naming_law_"


# ------------------------------------------------------------ the program text
class SpanParser(Parser):
    """The reference parser, plus the token span of each expression, its
    grouping parentheses included. The span fields of the AST leave those out,
    so a text edit cannot use them."""

    def __init__(self, toks):
        super().__init__(toks)
        self.spans = {}
        self.keep = []      # an `id()` is unique only while its node lives

    def _mark(self, method, **how):
        a = self.i
        node = getattr(Parser, method)(self, **how)
        if isinstance(node, A.Node):
            b = self.i - 1
            while b > a and self.toks[b].kind == "NEWLINE":
                b -= 1
            old = self.spans.get(id(node))
            if old:
                a, b = min(a, old[0]), max(b, old[1])
            else:
                self.keep.append(node)
            self.spans[id(node)] = (a, b)
        return node


for _m in ("parse_expr", "parse_pipe", "parse_or", "parse_and", "parse_cmp",
           "parse_add", "parse_mul", "parse_app", "parse_postfix", "parse_atom",
           "parse_paren", "parse_list", "parse_closure", "parse_toplevel",
           "parse_shape_stmt", "parse_let", "parse_fn"):
    setattr(SpanParser, _m, lambda self, _m=_m, **how: self._mark(_m, **how))


@dataclass
class Frame:
    """One scope. A new `let` goes before token `at`. `wrap` says how that `let`
    becomes legal there: `stmt` as it is, `result` with a `result` keyword after
    it, `brace` with a new block that ends after token `end`."""
    binders: set
    at: int
    wrap: str = "stmt"
    end: Optional[int] = None
    host: str = ""              # the head that owns a closure (`map`, `mirror`)
    body: Optional[A.Node] = None


@dataclass
class Site:
    """One expression that the test can move."""
    prog: "Program"
    node: A.Node                # the expression that gets a name, or loses it
    span: tuple                 # the tokens to replace
    path: tuple                 # the slots from the statement down to the node
    frames: list
    shape: Optional[str]
    let: Optional[tuple] = None         # inline: the tokens of the `let`
    frame: Optional[Frame] = None       # naming: the scope of the new `let`

    @property
    def slot(self):
        return self.path[-1]

    @property
    def root(self):
        return self.path[0]

    @property
    def kind(self):
        return kind_of(self.node)

    @property
    def text(self):
        return self.prog.text(self.prog.span(self.node))


def kind_of(n):
    if isinstance(n, A.Call):
        return n.head
    if isinstance(n, (A.Bin, A.Unary)):
        return n.op
    if isinstance(n, A.Pipe):
        return "|>" + kind_of(n.right)
    return type(n).__name__


def children(n):
    """(slot, child) for each direct expression child of `n`."""
    if isinstance(n, A.Call):
        for i, x in enumerate(n.pos):
            yield f"{n.head}#{i}", x
        for k, x in n.named.items():
            yield f"{n.head}.{k}", x
        for k, x in n.clause_expr.items():
            yield f"{n.head} {k}", x
        for k, x in n.blocks.items():
            yield f"{n.head} {k}", x
    elif isinstance(n, A.Pipe):
        yield "|>left", n.left
        yield "|>right", n.right
    elif isinstance(n, A.Bin):
        yield f"{n.op}left", n.left
        yield f"{n.op}right", n.right
    elif isinstance(n, A.Unary):
        yield n.op, n.operand
    elif isinstance(n, A.At):
        yield "@base", n.base
        yield "@coord", n.coord
    elif isinstance(n, A.Subscript):
        yield "[]base", n.base
        yield "[]index", n.index
    elif isinstance(n, A.FieldAcc):
        yield ".base", n.base
    elif isinstance(n, A.Range):
        yield "..lo", n.lo
        yield "..hi", n.hi
    elif isinstance(n, (A.VecLit, A.ListLit, A.ChoiceSet)):
        for i, x in enumerate(n.items):
            yield f"{type(n).__name__}#{i}", x


# The expression fields of each statement. `emit` names parts, so it has none.
STMT_SLOTS = {
    A.LetStmt: ("expr",), A.PartStmt: ("expr",), A.AnchorStmt: ("expr",),
    A.SurfaceStmt: ("expr",), A.WhereStmt: ("expr",), A.ExprStmt: (),
    A.ParamStmt: ("domain", "default"),
    A.AnimateStmt: ("domain", "period", "rate", "ease"),
    A.JointStmt: ("of", "on", "to", "by", "dof_domain", "dof_default", "dof_expr"),
    A.AttachStmt: ("shape", "to", "by", "at", "roll"),
    A.FinishStmt: ("target", "material", "inside"),
    A.BreakStmt: ("target", "fracture"),
    A.ReliefStmt: ("target", "depth", "material"),
    A.EmitStmt: (), A.ImportStmt: (), A.SequenceStmt: (), A.RangesetStmt: (), A.LoadoutStmt: (),
}
# A child here is not a value: a transform, or the head of an `alias.shape(…)`.
NOT_A_VALUE = ("|>right", "@apply#0")


def names_in(n, out=None):
    """Each name that `n` reads, the names that `n` binds included."""
    out = set() if out is None else out
    if isinstance(n, A.Name):
        out.add(n.id)
    elif isinstance(n, A.Call):
        out.add(n.head)
    if isinstance(n, A.Closure):
        names_in(n.body, out)
    elif isinstance(n, A.Block):
        for s in n.stmts:
            names_in(s.expr if isinstance(s, A.LetStmt) else s.body, out)
        names_in(n.result, out)
    elif isinstance(n, A.Node):
        for _, c in children(n):
            if c is not None:
                names_in(c, out)
    return out


def count_names(n, out):
    """Add to `out` each name of the statement `n`: [bindings, mentions]."""
    if isinstance(n, (list, tuple)):
        for x in n:
            count_names(x, out)
    elif isinstance(n, dict):
        count_names(list(n.values()), out)
    elif isinstance(n, A.Node):
        bound, read = [], []
        if isinstance(n, A.Name):
            read.append(n.id)
        elif isinstance(n, A.Call):
            read.append(n.head)
        elif isinstance(n, A.AnimateStmt):
            read.append(n.name)         # it names a channel
        elif not isinstance(n, A.FieldAcc) and getattr(n, "name", None):
            bound.append(n.name)
        if isinstance(n, A.JointStmt):
            bound.append(n.dof_name)
        if isinstance(n, (A.Closure, A.FnStmt)):
            bound += [p[0] for p in n.params]
        for i, names in enumerate((bound, read)):
            for x in names:
                out.setdefault(x, [0, 0])[i] += 1
        count_names(list(vars(n).values()), out)


class Program:
    """One source text, its sites, and the two rewrites."""

    def __init__(self, src):
        self.src = src
        self.toks = lex(src)
        self.parser = SpanParser(self.toks)
        self.nodes = self.parser.parse_program()
        starts = [0] + [m.end() for m in re.finditer("\n", src)]
        self.off = [starts[t.line - 1] + t.col - 1 for t in self.toks]
        self.sites, self.lets, self.uses = [], [], []
        shapes = [n for n in self.nodes if isinstance(n, A.ShapeDef)]
        self.instances = self._reach(
            {n.name for n in shapes}
            | {n.alias for n in self.nodes if isinstance(n, A.ImportStmt)})
        self.driven = self._reach(
            {s.name for n in shapes for s in n.body if isinstance(s, A.ParamStmt)})
        self.instanced = set()
        for n in shapes:
            for s in n.body:
                self.instanced |= self._mentions(s)
        for st in self.nodes:
            sp = self.parser.spans.get(id(st))
            if isinstance(st, A.ShapeDef):
                binders = {getattr(s, "name", "") for s in st.body}
                binders |= {s.dof_name for s in st.body if isinstance(s, A.JointStmt)}
                for s in st.body:
                    # the parser adds an `animate` for a bare `spin`: no text
                    sp = self.parser.spans.get(id(s))
                    if sp:
                        self._stmt(s, [Frame(binders, sp[0])], st.name)
            elif sp:
                self._stmt(st, [Frame(set(), sp[0])], None)

    @staticmethod
    def _mentions(s):
        c = {}
        count_names(s, c)
        return {k for k, (_, read) in c.items() if read}

    def _reach(self, names):
        """`names`, plus each `let` and `fn` that reads one of them."""
        names, size = set(names), -1
        stmts = [s for n in self.nodes
                 for s in (n.body if isinstance(n, A.ShapeDef) else [n])
                 if isinstance(s, (A.LetStmt, A.FnStmt))]
        while size != len(names):
            size = len(names)
            names |= {s.name for s in stmts if self._mentions(s) & names}
        return names

    # -- text
    def end(self, tok):
        t = self.toks[tok]
        return self.off[tok] + len(t.val) + {"KEYARG": 1, "STR": 2}.get(t.kind, 0)

    def text(self, span):
        return self.src[self.off[span[0]]:self.end(span[1])]

    def span(self, n):
        s = self.parser.spans.get(id(n))
        if s and isinstance(n, A.Call):
            # a clause (`f(x) on host`) joins the call after its span is marked
            for x in [*n.clause_expr.values(), *n.blocks.values()]:
                t = self.span(x)
                s = (s[0], max(s[1], t[1])) if t else s
        elif s is None and isinstance(n, (A.Bin, A.Pipe, A.Range)):
            # `a + b` of `a + b + c`: no parse method returns the inner node
            pair = (n.lo, n.hi) if isinstance(n, A.Range) else (n.left, n.right)
            l, r = map(self.span, pair)
            s = (l[0], r[1]) if l and r else None
            if s and self.toks[r[0] - 1].val in ("(", ","):
                s = None        # `union(a, b)`: the parser lowered a call form
        return s

    # -- the walk
    def _stmt(self, s, frames, shape):
        if isinstance(s, A.FnStmt):
            own = {p[0] for p in s.params}
            sites, uses = len(self.sites), len(self.uses)
            for e in s.defaults.values():       # a new `let` goes above the `fn`, so its
                self._expr(e, ("fn:default",), frames, shape)       # text reads no param
            self.sites[sites:] = [x for x in self.sites[sites:] if not names_in(x.node) & own]
            del self.uses[uses:]
            return self._body(s.body, {p[0] for p in s.params}, ("fn:body",), frames, shape)
        if isinstance(s, A.LetStmt):
            self.lets.append((s, self.parser.spans.get(id(s)), frames, shape))
        tag = s.jkind if isinstance(s, A.JointStmt) else type(s).__name__[:-4].lower()
        for f in STMT_SLOTS[type(s)]:
            x = getattr(s, f)
            if x is not None:
                self._expr(x, (f"{tag}:{f}",), frames, shape)

    def _body(self, body, binders, path, frames, shape):
        """A closure or `fn` body: a new scope."""
        host = path[-1].split(" ")[0]
        if isinstance(body, A.Block):
            binders = binders | {s.name for s in body.stmts}
            for s in body.stmts:
                sp = self.parser.spans[id(s)]
                self._stmt(s, frames + [Frame(binders, sp[0], host=host, body=body)], shape)
            at = sp[1]
            while not (self.toks[at].kind == "IDENT" and self.toks[at].val == "result"):
                at += 1
            f, body = Frame(binders, at, host=host, body=body), body.result
        else:
            sp = self.span(body)
            if sp is None:
                return
            prev = self.toks[sp[0] - 1]
            if prev.kind == "IDENT" and prev.val == "result":
                f = Frame(binders, sp[0] - 1)
            elif prev.kind == "SYM" and prev.val == "=":
                f = Frame(binders, sp[0], "brace", sp[1])
            else:
                f = Frame(binders, sp[0], "result")
            f.host, f.body = host, body
        self._expr(body, path + ("body",), frames + [f], shape)

    def _expr(self, n, path, frames, shape):
        if isinstance(n, A.Closure):
            return self._body(n.body, {p[0] for p in n.params}, path, frames, shape)
        site = Site(self, n, self.span(n), path, frames, shape)
        if isinstance(n, A.Name):
            self.uses.append(site)
        elif site.span and path[-1] not in NOT_A_VALUE:
            self.sites.append(site)
        for slot, c in children(n):
            if c is not None:
                self._expr(c, path + (slot,), frames, shape)

    # -- the two rewrites
    def naming_sites(self, pick):
        """Each expression, with the scope of its `let`: the scope that holds
        it, or (if `pick()`) the outermost scope of the shape that still binds
        each name it reads."""
        out = []
        for s in self.sites:
            f = s.frames[-1]
            if len(s.frames) > 1 and pick():
                used = names_in(s.node)
                for g in reversed(s.frames[:-1]):
                    if used & f.binders:
                        break
                    f = g
            out.append(Site(self, s.node, s.span, s.path, s.frames, s.shape, frame=f))
        return out

    def inline_sites(self):
        """Each `let` with one reader, if its value means the same there."""
        counts = {}
        for st in self.nodes:
            count_names(st, counts)
        cardinals = {n.name for st in self.nodes for n in _walk(st)
                     if isinstance(n, A.ParamStmt) and n.kind == "count"
                     or isinstance(n, A.LetStmt) and (n.ann or "").lower() == "count"}
        out = []
        for st, let, frames, shape in self.lets:
            if counts.get(st.name) != [1, 1]:
                continue
            for u in self.uses:
                if u.node.id != st.name:
                    continue
                inner = u.frames[len(frames):] if shape == u.shape else u.frames
                if any(names_in(st.expr) & f.binders for f in inner):
                    continue
                if st.ann and u.slot.endswith(":dof_expr"):
                    # the annotation sets the unit of the DOF (cheatsheet, UNITS
                    # BY SORT); without the `let` it is lost
                    continue
                if st.ann and "slide:dof_expr" in u.path:
                    # the same in a formula: `blink * lift` is a distance, and
                    # `blink * 0.36` is a ratio, a fraction of the rail
                    continue
                if st.ann and st.ann.lower() in ("distance", "length") \
                        and names_in(st.expr) & cardinals:
                    # `let wide: distance = n` is a conversion: `cube(n)` is an error
                    continue
                if u.path[0] in ("param:domain", "param:default") and thing(st.expr):
                    continue        # the name of the `let` is the name of the option
                out.append(Site(self, st.expr, u.span, u.path, u.frames, u.shape, let=let))
        return out

    def rewrite(self, sites):
        """The text with each site of `sites` rewritten. No two may overlap."""
        cut, lets, frame = [], {}, {}
        for k, s in enumerate(sites):
            at = (self.off[s.span[0]], self.end(s.span[1]))
            if s.let:
                cut.append((self.off[s.let[0]], self.end(s.let[1]), ""))
                cut.append((*at, f"({s.text})"))
            else:
                lets.setdefault(s.frame.at, []).append(f"let {FRESH}{k} = ({s.text})\n")
                frame[s.frame.at] = s.frame
                cut.append((*at, f"{FRESH}{k}"))
        for at, new in lets.items():
            f, o = frame[at], self.off[at]
            head, tail = {"stmt": ("", ""), "result": ("\n", "result "),
                          "brace": ("{ ", "result ")}[f.wrap]
            cut.append((o, o, head + "".join(new) + tail))
            if f.wrap == "brace":
                cut.append((self.end(f.end),) * 2 + ("\n}",))
        out, pos = [], 0
        for a, b, t in sorted(cut, key=lambda c: c[:2]):
            assert a >= pos, "two edits overlap"
            out += [self.src[pos:a], t]
            pos = b
        return "".join(out) + self.src[pos:]


def layers(sites, rng, limit):
    """Split `sites` into sets with no overlap. `limit` sets at most."""
    left = list(sites)
    rng.shuffle(left)
    for _ in range(limit):
        layer, rest, taken = [], [], []
        for s in left:
            foot = [s.span] + ([s.let] if s.let else [])
            if all(y < a or x > b for a, b in taken for x, y in foot):
                taken += foot
                layer.append(s)
            else:
                rest.append(s)
        if not layer:
            return
        yield layer
        left = rest


# ------------------------------------------------------------ the results
# Fields that hold the text or the place of an expression, not its value: the
# IDE's edit metadata (spec/aitna_asset_ir.md) and two labels. Any key that ends
# in `source_ref` is one too.
PROVENANCE = {
    "source", "placement_target", "placement_kind", "placement_anchor_kind",
    "placement_value", "placement_basis_u", "placement_basis_v", "scale_kind",
    "mount", "mount_kind", "mount_value", "mount_basis_u", "mount_basis_v",
    "choice_labels",
    "ease",             # `ChannelRec.ease` is a label only (opsem §9.2)
    "label",            # what the program calls a material: a `let` round it is that name
}


def strip(v, key=""):
    """The asset JSON without provenance."""
    if isinstance(v, dict):
        return {k: strip(x, k) for k, x in v.items()
                if not k.endswith("source_ref") and k not in PROVENANCE}
    if isinstance(v, list):
        if key == "spans":          # which faces share a statement, not where it is
            seen = {}
            return [seen.setdefault(json.dumps(x), len(seen)) for x in v]
        if key == "skips":          # `shape:attach@5: …`
            return [re.sub(r"@\d+", "@", x) for x in v]
        return [strip(x) for x in v]
    return v


def show(v):
    s = v if isinstance(v, str) else json.dumps(v, ensure_ascii=False)
    return s if len(s) < 160 else s[:160] + "…"


def first_diff(a, b, path="$"):
    if type(a) is type(b) and isinstance(a, dict):
        for k in sorted(set(a) | set(b)):
            if k not in a or k not in b:
                return (f"{path}.{k}: {show(a[k]) if k in a else 'absent'} became "
                        f"{show(b[k]) if k in b else 'absent'}")
            d = first_diff(a[k], b[k], f"{path}.{k}")
            if d:
                return d
        return None
    if type(a) is type(b) and isinstance(a, list) and len(a) == len(b):
        return next((d for i, (x, y) in enumerate(zip(a, b))
                     if (d := first_diff(x, y, f"{path}[{i}]"))), None)
    # `repr` keeps `1` from `1.0` and `0.0` from `-0.0`
    return None if repr(a) == repr(b) else f"{path}: {show(a)} became {show(b)}"


ERRORS = "checker errors"       # the result key beside the shape names


def verdict(base, new):
    """Why `new` breaks the law, or None. A shape that does not compile in the
    original program is not judged."""
    if ERRORS not in new:
        return new.get("", "no result")
    if base[ERRORS] != new[ERRORS]:
        return f"{ERRORS}: {base[ERRORS]} became {new[ERRORS]}"
    for shape, v in base.items():
        if isinstance(v, str):
            continue
        w = new.get(shape, "the shape is gone")
        d = w if isinstance(w, str) else first_diff(v, w)
        if d:
            return f"{shape}: {d}"
    return None


# ------------------------------------------------------------ the kernels
def corpus():
    from grammar_freeze.corpus import tested
    return tested(sorted({os.path.relpath(f, REPO) for g in GLOBS
                          for f in glob.glob(os.path.join(REPO, g), recursive=True)}))


class PythonKernel:
    name = "python"

    def run(self, jobs):
        """[(path, source)] -> [{ERRORS: codes, shape: asset JSON or error text}]"""
        from grammar_freeze.forkmap import fork_map
        return fork_map(lambda j: self._one(*j), jobs, lambda j: len(j[1]))

    def _one(self, rel, src):
        home = os.path.join(REPO, os.path.dirname(rel))
        r = check_text(src, rel, improvements=False, base_dir=home)
        try:
            nodes = picks.program(Parser(lex(src)).parse_program(), home)
        except Exception as e:  # noqa: BLE001 — any refusal is a result
            return {"": f"parse: {e}"}
        out = {ERRORS: sorted(d.code for d in r.errors)}
        for n in nodes:
            if isinstance(n, A.ShapeDef):
                try:
                    with contextlib.redirect_stdout(io.StringIO()):
                        ir = IR.compile_ir(n, {}, program=nodes, source=rel, base_dir=home)
                    out[n.name] = strip(IR.asset_to_json(ir))
                except Exception as e:  # noqa: BLE001
                    out[n.name] = f"{type(e).__name__}: {e}"
        return out


class RustKernel:
    name = "rust"
    WORKERS = 2

    def __init__(self, binary):
        self.bin = os.path.abspath(binary)
        # a mutant sits beside its original, so that its imports resolve
        self.tmp = tempfile.TemporaryDirectory()
        for f in corpus():
            d = os.path.join(self.tmp.name, f)
            os.makedirs(os.path.dirname(d), exist_ok=True)
            shutil.copy(os.path.join(REPO, f), d)

    def _call(self, chunk):
        def call(verb, *paths):
            p = subprocess.run([self.bin, verb, "--json", *paths],
                               capture_output=True, text=True)
            return [json.loads(x) for x in p.stdout.splitlines()]
        out = {p: {} for p in chunk}
        checked = call("check", *chunk)
        assert len(checked) == len(chunk), "`aitna check` gives one line for each file"
        for p, e in zip(chunk, checked):
            if e["parsed"]:
                out[p][ERRORS] = sorted(d["code"] for d in e["diags"]
                                        if d["code"].startswith("E-"))
            else:
                out[p][""] = f"parse: {e['parse_error']}"
        def add(p, e):
            out[p][e["shape"]] = strip(json.loads(e["wire"])) if "wire" in e else e["error"]

        refused = set()
        for e in call("compile", *chunk):
            if "shape" in e:
                add(e["path"], e)
            elif "errors" in e:
                refused.add(e["path"])
        # The command refuses a FILE that the checker refuses. In a directory it compiles each
        # one, and the law holds there too.
        for home in sorted({os.path.dirname(p) for p in refused}):
            for e in call("compile", home):
                p = os.path.join(home, e["path"])
                if p in refused and "shape" in e:
                    add(p, e)
        return [out[p] for p in chunk]

    def run(self, jobs):
        paths = []
        for i, (rel, src) in enumerate(jobs):
            p = os.path.join(self.tmp.name, os.path.dirname(rel), f"{FRESH}{i}.aitna")
            with open(p, "w") as fh:
                fh.write(src)
            paths.append(p)
        chunks = [paths[i:i + 40] for i in range(0, len(paths), 40)]
        with concurrent.futures.ThreadPoolExecutor(self.WORKERS) as ex:
            out = [r for rows in ex.map(self._call, chunks) for r in rows]
        for p in paths:
            os.unlink(p)
        return out


# ------------------------------------------------------------ the exceptions
@dataclass
class Row:
    id: str
    why: str
    kernels: tuple              # the kernels where the pair fails
    match: Callable             # Site -> bool: the sites that the sweep leaves out
    inline: str                 # the minimal pair
    named: str
    code: Optional[str] = None  # SYNTAX: the checker error of the named program


BOTH, PY, RS = ("python", "rust"), ("python",), ("rust",)


def shape(body, before=""):
    return f"{before}x = shape {{\n{body}\n}}\n"


def thing(n):
    """Is `n` an option of a pick, and not a number of a choice set?"""
    return isinstance(n, (A.FieldAcc, A.VecLit, A.Pipe)) or (
        isinstance(n, A.Call) and n.head not in vocab.SCALAR_FNS)


def pair(before, expr, use, prelude=""):
    """`use` has one `%s`: the expression, then its name."""
    return (shape(before + use % expr, prelude),
            shape(before + f"  let v = {expr}\n" + use % "v", prelude))


BOX = "  part b = cube(1)\n  surface top = planar(normal: (0, 0, 1)) on b\n"
PAINT = "  let red = material(base_colour: (1, 0, 0))\n"
LEG = """leg = shape {
  param t: angle in -1..1 = 0
  part p = cube(0.1)
  anchor pin = axis(segment((0, 0, 0), (1, 0, 0)))
  joint j = hinge p to:pin -> q = t
}
"""
RINGS = ("  let hi = ring(count: 3, radius: 0.3) |> move((0, 0, 1))\n"
         "  let lo = ring(count: 3, radius: 0.4)\n")
D = "  param d: angle in 0..1 = 0\n"
ROW = "linear(count: 2, offset: (0, 0.3, 0)) of { i: index -> leg(t: i * 0.1) }"
TONES = ("  finish p with:(material(base_colour: texture(pattern: checker, scale: 4, "
         "colours: %s)))")
PIN = ("pin = shape {\n  let r0 = 0.2\n  param r: distance in 0.1..0.5 = %s\n"
       "  part p = cyl(r, 1)\n}\n")


SYNTAX = [
    Row("seat-subject", "`attach` and a joint seat a PART or an instance call; a `let` is "
        "not a part", BOTH,
        lambda s: s.root == "attach:shape" and len(s.path) == 1
        or s.root.endswith(":of") and len(s.path) == 1,
        *pair(BOX, "leg()", "  attach %s to:top at:(0.5, 0.5) by:pin", LEG), "E-REL-SUBJECT"),
    Row("bare-by", "a bare name after `by:` is a port of the subject", BOTH,
        lambda s: s.root.endswith(":by") and len(s.path) == 1,
        *pair(BOX + "  part q = cube(0.2)\n", "(planar(normal: (0, 0, -1)) on q)",
              "  attach q to:top at:(0.5, 0.5) by:%s"), "E-PORT-MISSING"),
    Row("point-list", "`polyline` and `catmull` take a list literal (AF-25 asks for more)",
        BOTH, lambda s: s.slot in ("polyline#0", "catmull#0") and s.kind == "ListLit",
        *pair("", "[(0, 0, 0), (1, 0, 0), (1, 1, 0)]",
              "  part p = sweep(disc(0.01)) along (polyline(%s))"), "E-ARG"),
    Row("loft-list", "`loft([a, b, c])` takes a list literal (smooth-loft plan, L5)", BOTH,
        lambda s: s.slot == "loft#0" and s.kind == "ListLit",
        *pair("", "[disc(1), disc(2) |> move((0, 0, 1)), disc(1) |> move((0, 0, 2))]",
              "  part p = loft(%s)"), "E-ARG"),
    Row("loft-ruled", "`ruled:` of a `loft` is the word `true` or `false`", BOTH,
        lambda s: s.slot == "loft.ruled",
        *pair("", "true", "  part p = loft([disc(1), disc(2) |> move((0, 0, 1)), "
              "disc(1) |> move((0, 0, 2))], ruled: %s)"), "E-ARG"),
    Row("sweep-corner", "`corner:` of a `sweep` is a word or the form `fillet(r)`", BOTH,
        lambda s: s.slot == "sweep.corner",
        *pair("", "fillet(0.1)", "  part p = sweep(disc(0.01), corner: %s) along "
              "(polyline([(0, 0, 0), (1, 0, 0), (1, 1, 0)]))"), "E-ARG"),
    Row("polygon-z", "the z of a `polygon` point is a literal 0", BOTH,
        lambda s: "polygon#0" in s.path and s.slot == "VecLit#2",
        *pair("", "0", "  part p = polygon([(0, 0, %s), (1, 0, 0), (0, 1, 0)]) |> extrude(1)"),
        "E-POLYGON-FLAT"),
    Row("texture-range", "the `range:` of a texture is a literal pair", BOTH,
        lambda s: s.slot == "texture.range",
        *pair("  part b = cube(1)\n", "(0.2, 0.8)",
              "  finish b with:(material(roughness: texture(pattern: noise, scale: 4, range: %s)))"),
        "E-ARG"),
    Row("material-cycle", "`finish … with:[a, b]` is a list literal", BOTH,
        lambda s: s.path == ("finish:material",) and s.kind == "ListLit",
        *pair("  part b = cube(1)\n" + PAINT, "[red, red]", "  finish b with:%s"), "E-SORT"),
    Row("range-pair", "`surface @ (a..b, c..d)` is a literal pair of ranges", BOTH,
        lambda s: s.slot == "@coord" and s.kind == "VecLit"
        and any(isinstance(x, A.Range) for x in s.node.items),
        *pair(BOX, "(0..1, 0.2..0.5)", "  surface s = top @ %s"), "E-SORT"),
    Row("faces-from-operand", "the operand of `faces from h(normal: …)` is the NAME `h` with "
        "a face filter (GRAMMAR_SPEC §1.4)", BOTH,
        lambda s: s.slot == "faces from",
        *pair(PAINT + "  let c = cube(0.5)\n  part b = cube(1) ∖ (c |> move((0, 0, 0.5)))\n",
              "c(normal: (0, 0, 1))", "  finish (faces from %s) with:red")),
    Row("break-cracks", "the cracks of a `break` are written there: a `fracture(…)` with no solid is "
        "no value", BOTH,
        lambda s: s.root == "break:fracture" and len(s.path) == 1,
        *pair("  part b = cube(1)\n", "fracture(count: 5)", "  break b with:%s"), "E-ARG"),
    Row("break-target", "a `break` takes the NAMES of parts of its shape, in a list of names too", BOTH,
        lambda s: s.root == "break:target" and len(s.path) == 1,
        *pair("  part b = cube(1)\n  part c = cube(1) |> move((3, 0, 0))\n", "[b, c]",
              "  break %s with: fracture(count: 5)"), "E-ARG"),
    Row("option-name", "the text of an option of a pick is its NAME (opsem §4.2)", BOTH,
        lambda s: s.root in ("param:domain", "param:default") and thing(s.node),
        *pair("  let ball = sphere(0.1)\n", "cube(0.1)",
              "  param pull: Solid in <ball, %s> = ball\n  part b = pull")),
]

KNOWN = [
    Row("AF-25-of", "`of v` of a named list", BOTH,
        lambda s: s.kind == "ListLit" and s.slot.endswith(" of"),
        *pair("", "[cube(0.1), sphere(0.1)]",
              "  part p = linear(count: 4, offset: (0.3, 0, 0)) of %s")),
]


PORTED = LEG.replace("  anchor", "  anchor top = planar(normal: (0, 0, 1)) on p\n"
                     "  anchor fr = frame(origin: (0, 0, 0.1), normal: (0, 1, 0))\n  anchor")
CUT = "plane(normal: (0, 0, 1), at: (0, 0, %s))"
CUTTER = "  let v = halfspace(normal: (1, 0, 0), at: (0.1, 0, 0))\n"
DYE = "  fn dye(c: Vec3 = (1, 0, 0), m: ratio = 0.5): Material = material(base_colour: c, metallic: m)\n"
MARK = PAINT + BOX + "  surface m = disc(0.1) on top @ (0.3, 0.3)\n"
ON_CUT = "  part p = grid(rows: 1, cols: 1) on f of { cube(0.1) }"
TWO = "  part p = map(count: 2) of { i: index -> %s }"

PAINTED = ("let steel = material(base_colour: (0, 0, 1))\nm = shape {\n  part a = cube(0.1)\n"
           "  part b = cube(0.1) |> move((0, 0, 1))\n  finish a with: steel\n"
           "  finish b with: material(base_colour: (1, 0, 0))\n}\n")

# A defect that is fixed -> (the inline program, the named program).
HOLDS = {
    "AF-40": (shape("  part p = mirror(axis: x) of { cube(0.1) |> move((0.3, 0, 0)) }"),
              shape("  part p = mirror(axis: x) of {\n    let v = (0.3, 0, 0)\n"
                    "    result cube(0.1) |> move(v) }")),
    "AF-40, a binder": (
        shape("  part p = mirror(axis: x) of { i: index -> cube(0.1 + i * 0.1) }"),
        shape("  part p = mirror(axis: x) of { i: index ->\n    let v = 0.1 + i * 0.1\n"
              "    result cube(v) }")),
    "AF-40, scatter": (
        shape(BOX + "  part p = scatter(count: 3, seed: 1) on top of { cube(0.05) }"),
        shape(BOX + "  part p = scatter(count: 3, seed: 1) on top of {\n    let v = 0.05\n"
              "    result cube(v) }")),
    "AF-40, chain": (
        shape(D + "  part p = chain(count: 3, gap: 0.1) of { i: index -> leg(t: d + i * 0.1) }",
              LEG),
        shape(D + "  part p = chain(count: 3, gap: 0.1) of { i: index ->\n"
              "    let v = d + i * 0.1\n    result leg(t: v) }", LEG)),
    "AF-40, a `fn` in the block": (
        shape(TWO % "leg(t: i * 0.1)", LEG),
        shape("  part p = map(count: 2) of { i: index ->\n    fn g(k: index): angle = k * 0.1\n"
              "    let v = g(i)\n    result leg(t: v) }", LEG)),
    "AF-41": pair("", "leg()", "  part p = %s", LEG),
    "AF-41, in a block": (
        shape(TWO % "leg(t: i * 0.1) |> move((0, 0, i * 0.2))", LEG),
        shape("  part p = map(count: 2) of { i: index ->\n    let z = i * 0.2\n"
              "    let u = leg(t: i * 0.1)\n    let v = u |> move((0, 0, z))\n    result v }", LEG)),
    # A pipe on a layout reads the scope of the pipe, and the layout reads its own.
    "AF-320, mirror": pair(
        "  let d = 0.3\n", ROW, "  part p = mirror(axis: x) of { %s |> move((d, 0, 0)) }", LEG),
    "AF-320, radial": pair(
        "", ROW, "  part p = radial(count: 3, radius: 1) of { i: index -> %s |> rotx(i * 0.1) }", LEG),
    "AF-320, two levels": pair(
        "", ROW, "  part p = mirror(axis: x) of { linear(count: 2, offset: (0, 0, 1)) of "
        "{ j: index -> %s |> move((0.3 + j, 0, 0)) } |> rotz(0.2) }", LEG),
    "AF-320, chain": pair(
        "  let d = 0.3\n", ROW, "  part p = chain(count: 2, gap: 0.1) of { %s |> move((d, 0, 0)) }", LEG),
    "AF-320, a measured turn": pair(
        "  let d = 0.3\n", ROW,
        "  part p = mirror(axis: x) of { %s |> rotz(d, about: center) |> move((d, 0, 0)) }", LEG),
    "AF-320, a `let` in the block": pair(
        "  let d = 5\n", ROW, "  part p = mirror(axis: x) of {\n    let d = 0.3\n"
        "    result %s |> move((d, 0, 0)) }", LEG),
    "AF-320, two hops": (
        shape("  let d = 0.3\n  part p = mirror(axis: x) of { (" + ROW
              + " |> move((0, d, 0))) |> move((d, 0, 0)) }", LEG),
        shape("  let d = 0.3\n  let u = " + ROW + "\n  let v = u |> move((0, d, 0))\n"
              "  part p = mirror(axis: x) of { v |> move((d, 0, 0)) }", LEG)),
    # A file-level `let` reads the file, whatever the shape binds.
    "AF-320, a layout of the file": (
        shape("  let d = 0.3\n  part p = " + ROW + " |> move((d, 0, 0))", LEG + "let d = 5\n"),
        shape("  let d = 0.3\n  part p = v |> move((d, 0, 0))",
              LEG + "let d = 5\nlet v = " + ROW + "\n")),
    "AF-320, a value of the file": (
        shape("  let d = 0.3\n  part p = cube(d) |> move((0, 0, 5))"),
        shape("  let d = 0.3\n  part p = cube(d) |> move(v)", "let d = 5\nlet v = (0, 0, d)\n")),
    "AF-320, a value of the file and a param": (
        shape("  param d: distance in 0..1 = 0.3\n  part p = cube(d) |> move((0, 0, 5))"),
        shape("  param d: distance in 0..1 = 0.3\n  part p = cube(d) |> move(v)",
              "let d = 5\nlet v = (0, 0, d)\n")),
    "AF-320, frames of the file": (
        shape("  let d = 0.3\n  part p = place(ring(count: 3, radius: d) |> move((0, 0, 5))) "
              "of { leg() }", LEG),
        shape("  let d = 0.3\n  let r = d\n  part p = place(v) of { leg() }",
              LEG + "let d = 5\nlet r = 9\nlet v = ring(count: 3, radius: 0.3) |> move((0, 0, d))\n")),
    "AF-320, a list of colours of the file": (
        shape("  let c: Vec3 = (0, 1, 0)\n  part p = cube(1)\n" + TONES % "[(1, 0, 0), (0, 0, 1)]"),
        shape("  let c: Vec3 = (0, 1, 0)\n  part p = cube(1)\n" + TONES % "v",
              "let c: Vec3 = (1, 0, 0)\nlet v = [c, (0, 0, 1)]\n")),
    "AF-41, nested layouts": (
        shape("  part p = ring(count: 2, radius: 1) of { i: index -> linear(count: 2, "
              "offset: (0, 0, 1)) of { j: index -> leg(t: i * 0.1 + j * 0.2) } }", LEG),
        shape("  part p = ring(count: 2, radius: 1) of { i: index ->\n    let a = i * 0.1\n"
              "    let v = linear(count: 2, offset: (0, 0, 1)) of { j: index ->\n"
              "      let b = j * 0.2\n      result leg(t: a + b) }\n    result v }", LEG)),
    "AF-41, the frames of `place`": (
        shape("  part p = place(ring(count: 3, radius: 1) |> rotx(1)) of { leg() }", LEG),
        shape("  let r = ring(count: 3, radius: 1)\n  let v = r |> rotx(1)\n"
              "  let w = place(v) of { leg() }\n  part p = w", LEG)),
    "AF-41, a file-level `let`": (
        shape("  param h: angle in 0..1 = 0.1\n  part p = leg(t: 0.5)", LEG),
        shape("  param h: angle in 0..1 = 0.1\n  part p = v",
              LEG + "let h = 0.5\nlet v = leg(t: h)\n")),
    "AF-41, a binder with the name of a param": (
        shape(D + TWO % "leg(t: d) |> move((i, 0, 0))", LEG),
        shape(D + "  let v = leg(t: d)\n"
              "  part p = map(count: 2) of { d: index -> v |> move((d, 0, 0)) }", LEG)),
    "AF-42": pair(D + "  part a = leg()\n  part q = cube(0.1)\n", "a.pin",
                  "  joint k = hinge q to:%s -> s = d", LEG),
    "AF-42, a frame port": pair(D + "  part a = leg()\n  part q = cube(0.1)\n", "a.fr",
                                "  joint k = hinge q to:%s -> s = d", PORTED),
    "AF-42, a second name of the instance": (
        shape(D + "  part a = leg()\n  part q = cube(0.1)\n"
              "  joint k = hinge q to:a.pin -> s = d", LEG),
        shape(D + "  part a = leg()\n  part q = cube(0.1)\n  let v = a\n"
              "  joint k = hinge q to:v.pin -> s = d", LEG)),
    "AF-42, a file-level axis": (
        shape(D + "  part q = cube(0.1)\n"
              "  joint k = hinge q to:(axis(segment((0, 0, 0.36), (1, 0, 0.52)))) -> s = d"),
        shape(D + "  part q = cube(0.1)\n  joint k = hinge q to:v -> s = d",
              "let v = axis(segment((0, 0, 0.36), (1, 0, 0.52)))\n")),
    "AF-25": pair("", "[cube(1), sphere(1)]", "  part p = group(%s)"),
    "AF-25, a polygon": pair("", "[(0, 0), (1, 0), (0, 1)]", "  part p = polygon(%s) |> extrude(1)"),
    "AF-25, a weld": pair("", "[cube(1), sphere(1)]", "  part p = weld(%s)"),
    "AF-25, a weld of a group": pair("", "[cube(1), sphere(1)]", "  part p = weld(group(%s))"),
    "AF-25, in a block": (
        shape(TWO % "group([cube(1 + i), sphere(1)])"),
        shape("  part p = map(count: 2) of { i: index ->\n    let v = [cube(1 + i), sphere(1)]\n"
              "    result group(v) }")),
    "AF-49": (shape("  part a = pin()", PIN % "0.2"), shape("  part a = pin()", PIN % "r0")),
    "AF-49, a name of the caller": (
        shape("  let r0 = 0.4\n  part a = pin()", PIN % "0.2"),
        shape("  let r0 = 0.4\n  part a = pin()", PIN % "r0")),
    "AF-54": pair(D + "  part q = cube(0.1)\n  let f = frame(origin: (0, 0, 1), normal: (0, 1, 0))\n",
                  "f.normal", "  joint k = hinge q to:%s -> s = d"),
    "AF-43": pair("", CUT % 0.5, "  part b = sphere(1) ∩ halfspace(%s)"),
    "AF-43, two hops": (
        shape(f"  part b = sphere(1) ∩ halfspace({CUT % 0.5})"),
        shape(f"  let u = {CUT % 0.5}\n  let v = u\n  part b = sphere(1) ∩ halfspace(v)")),
    "AF-43, in a block": (
        shape("  part b = map(count: 2) of { i: index -> "
              f"sphere(1) ∩ halfspace({CUT % '(i * 0.1)'}) }}"),
        shape("  part b = map(count: 2) of { i: index ->\n"
              f"    let v = {CUT % '(i * 0.1)'}\n    result sphere(1) ∩ halfspace(v) }}")),
    "AF-43, a binder with the name of a `let`": (
        shape(f"  let q = 0.3\n  part b = map(count: 2) of {{ i: index -> "
              f"sphere(1 + i) ∩ halfspace({CUT % 'q'}) }}"),
        shape(f"  let q = 0.3\n  let v = {CUT % 'q'}\n"
              "  part b = map(count: 2) of { q: index -> sphere(1 + q) ∩ halfspace(v) }")),
    "AF-44": pair(BOX, "(0.2, 0.5)", "  part s = cube(0.1) |> move(top @ %s)"),
    "AF-44, a sum": pair(BOX, "(0.1, 0.2) + (0.1, 0.3)",
                         "  part s = cube(0.1) |> move(top @ %s)"),
    "AF-44, a mark": pair(PAINT + BOX, "(0.3, 0.4)",
                          "  surface m = disc(0.1) on top @ %s\n  finish m with:red"),
    "AF-45": pair("  part b = cube(1)\n", "axis(segment((0, 0, 0.36), (0, 0, 0.52)))",
                  "  anchor a = %s"),
    "AF-46": pair(PAINT + BOX, "(planar(normal: (0, 0, 1)) on b)", "  finish %s with:red"),
    "AF-46, a part": pair(PAINT + BOX, "b", "  finish %s with:red"),
    "AF-415, a fn by its name": pair(DYE + BOX, "dye", "  finish b with: %s"),
    "AF-415, a fn with some arguments": pair(DYE + BOX, "dye(m: 0.2)", "  finish b with: %s"),
    "AF-415, a default": (
        shape("  fn slab(w: distance = 0.2, h: distance = 2 * w): Solid = cube((w, w, h))\n  part p = slab"),
        shape("  let v = 0.2\n  fn slab(w: distance = v, h: distance = 2 * w): Solid = cube((w, w, h))\n"
              "  let one = slab\n  part p = one")),
    "AF-46, a part of an instance": pair(PAINT + "  part a = leg()\n", "a.p",
                                         "  finish %s with:red", LEG),
    "AF-46, the host": pair(PAINT + BOX, "(b |> move((0, 0, 0)))",
                            "  finish (planar(normal: (0, 0, 1)) on %s) with:red"),
    "AF-46, a mark": (shape(MARK + "  finish m with:red"),
                      shape(PAINT + BOX + "  let v = disc(0.1) on top\n"
                            "  surface m = v @ (0.3, 0.3)\n  finish m with:red")),
    "AF-46, a raised mark": (
        shape(MARK + "  emboss m depth: 0.01\n  finish m with:red"),
        shape(MARK + "  let v = m\n  emboss v depth: 0.01\n  finish m with:red")),
    "AF-47": pair("  let c = cube((1.2, 0.8, 0.1))\n", "(planar(normal: (0, -1, 0)) on c)",
                  "  part p = c |> (panel(rows: 2, cols: 2, gap: 0.01, depth: 0.02) on %s)"),
    "AF-48": pair(RINGS, "0.06", "  part p = connect(hi, lo) with strut(cyl, %s)"),
    "AF-48, the strut": pair(RINGS, "strut(cyl, 0.06)",
                             "  part p = connect(hi, lo) with %s"),
    "AF-48, in a `fn`": (
        shape(RINGS + "  part p = connect(hi, lo) with strut(cyl, 0.06)"),
        shape(RINGS + "  fn f(t: length): Group = {\n    let v = t\n"
              "    result connect(hi, lo) with strut(cyl, v) }\n  part p = f(0.06)")),
    "AF-50": (shape(D + TWO % "leg(t: d + i * 0.1)", LEG),
              shape(D + "  part p = map(count: 2) of { i: index ->\n    let v = d + i * 0.1\n"
                    "    result leg(t: v) }", LEG)),
    "AF-51": pair(D + "  part a = leg(t: d)\n",
                  "grid(rows: 1, cols: 2) on (a.top) of { cube(0.01) }", "  part p = %s", PORTED),
    "AF-52": (shape(CUTTER + "  part b = cube(1) ∩ v\n  surface f = faces from v\n" + ON_CUT),
              shape(CUTTER + "  let c = v\n  part b = cube(1) ∩ c\n  surface f = faces from c\n"
                    + ON_CUT)),
    "AF-52, one name for each use": (
        shape(CUTTER + "  part b = cube(1) ∩ v\n  surface f = faces from v\n" + ON_CUT),
        shape(CUTTER + "  let c = v\n  part b = cube(1) ∩ v\n  surface f = faces from c\n"
              + ON_CUT)),
    "AF-53": pair(BOX, "(0.2, 0.3)",
                  "  part p = grid(rows: 2, cols: 2, gap: %s) on top of { cube(0.1) }"),
    "AF-53, a range": pair(BOX, "0.1..0.9", "  part p = grid(rows: 2, cols: 2, "
                           "spread: (%s, 0.2..0.8)) on top of { cube(0.1) }"),
    "AF-53, in a `fn`": (
        shape(BOX + "  part p = grid(rows: 2, cols: 2, spread: (0.1..0.9, 0.2..0.8)) on top of "
              "{ cube(0.1) }"),
        shape(BOX + "  fn f(n: count): Group = {\n    let v = 0.1..0.9\n    result grid(rows: n, "
              "cols: 2, spread: (v, 0.2..0.8)) on top of { cube(0.1) } }\n  part p = f(2)")),
    "AF-53, `linear`": pair(BOX, "0.2..0.8",
                            "  part p = linear(count: 2, spread: %s) on top of { cube(0.1) }"),
    "AF-55": (shape(BOX + "  surface m = ring(count: 3, radius: 0.2) on top of { disc(0.02) }\n"
                    "  emboss m depth: 0.01"),
              shape(BOX + "  surface m = ring(count: 3, radius: 0.2) on top of {\n"
                    "    let v = 0.02\n    result disc(v) }\n  emboss m depth: 0.01")),
    "a definition sees its own scope": (
        shape(D + "  let w = d + 0.2\n" + TWO % "cube(w) |> move((i, 0, 0))"),
        shape(D + "  let w = d + 0.2\n"
              "  part p = map(count: 2) of { d: index -> cube(w) |> move((d, 0, 0)) }")),
    # a unit has materials of its own at each use, through a name too
    "AF-150": pair("", "m()", "  part p = linear(count: 3, offset: (0.5, 0, 0)) of { %s }",
                   PAINTED),
    "AF-150, two parts": (
        shape("  part p = m()\n  part q = m() |> move((1, 0, 0))", PAINTED),
        shape("  let v = m()\n  part p = v\n  part q = v |> move((1, 0, 0))", PAINTED)),
    "AF-150, a name of a name": (
        shape("  part p = linear(count: 3, offset: (0.5, 0, 0)) of { m() }", PAINTED),
        shape("  let u = m()\n  let v = u\n"
              "  part p = linear(count: 3, offset: (0.5, 0, 0)) of { v }", PAINTED)),
}


# An argument that its site cannot read -> the text of the skip row. A default in its
# place would be silent.
REFUSED = {
    "a plane that is a number": (
        shape("  part b = sphere(1) ∩ halfspace(5)"), "halfspace(…) needs a plane"),
    "a plane that a `fn` receives": (
        shape("  fn f(p: Solid): Solid = sphere(1) ∩ halfspace(p)\n"
              f"  part b = f({CUT % 0.5})"), "halfspace(…) needs a plane"),
    "a panel on a solid": (
        shape("  let c = cube(1)\n  part p = c |> (panel(rows: 2, cols: 2) on c)"),
        "panel: `on` needs a face selector"),
    "a member that a `fn` receives": (
        shape(RINGS + "  fn f(s: Solid): Solid = connect(hi, lo) with strut(s)\n"
              "  part p = f(cyl(0.02, 0.06))"), "write `strut(cyl, <thickness>)`"),
    "a member that is a call": (
        shape(RINGS + "  part p = connect(hi, lo) with strut(cyl(0.02, 0.06))"),
        "write `strut(cyl, <thickness>)`"),
    "a member that names a call": (
        shape(RINGS + "  let v = cyl(0.02, 0.06)\n  part p = connect(hi, lo) with strut(v)"),
        "write `strut(cyl, <thickness>)`"),
    "a joint on a solid": (
        shape(D + "  part q = cube(0.1)\n  part r = cube(1)\n"
              "  joint k = hinge q to:r -> s = d"), "the `to:` target gives no line"),
}


def check_pairs(kernel):
    """Each pair of `HOLDS`: a fixed defect that came back. Then `REFUSED`."""
    bad = []
    res = kernel.run([("aitna/gallery/row.aitna", t) for t, _ in REFUSED.values()])
    for (name, (_, text)), r in zip(REFUSED.items(), res):
        x = r.get("x")
        if not isinstance(x, dict) or not any(text in s for s in x["skips"]):
            bad.append(f"refusal {name}: no skip row says {text!r}: {show(x)}")
    res = kernel.run([("aitna/gallery/row.aitna", t) for p in HOLDS.values() for t in p])
    for i, name in enumerate(HOLDS):
        base, new = res[2 * i], res[2 * i + 1]
        if base.get(ERRORS) != [] or any(
                isinstance(v, str) or k != ERRORS and v["skips"] for k, v in base.items()):
            bad.append(f"pair {name}: the inline program is not clean: {show(base)}")
        elif v := verdict(base, new):
            bad.append(f"pair {name}: {v}")
    return bad


def check_rows(kernel):
    """Each row against its own pair: a stale row, or a fault that spread."""
    bad = []
    rows = SYNTAX + KNOWN
    res = kernel.run([("aitna/gallery/row.aitna", t) for r in rows for t in (r.inline, r.named)])
    for i, r in enumerate(rows):
        base, new = res[2 * i], res[2 * i + 1]
        if base.get(ERRORS) != [] or any(isinstance(v, str) for v in base.values()):
            bad.append(f"row {r.id}: the inline program is not clean: {show(base)}")
            continue
        v = verdict(base, new)
        if kernel.name not in r.kernels:
            if v:
                bad.append(f"row {r.id}: {kernel.name} fails too now — {v}")
        elif not v:
            bad.append(f"row {r.id} is STALE: {kernel.name} obeys the law here now. Delete the "
                       f"row (or the kernel) and close its entry. [{r.why}]")
        elif r.code and r.code not in new.get(ERRORS, []):
            bad.append(f"row {r.id}: expected {r.code}, got {v}")
    return bad


# ------------------------------------------------------------ the sweep
def sweep(kernel, seed, full=False, assets=None, depth=1):
    """Returns (failures, counts). A failure is (path, sites, verdict)."""
    rng = random.Random(seed)
    progs = {}
    for f in corpus():
        name = os.path.basename(f)[:-len(".aitna")]
        if assets and name not in assets or not (full or assets) and name in SLOW:
            continue
        with open(os.path.join(REPO, f)) as fh:
            src = fh.read()
        progs[f] = Program(src)
    base = dict(zip(progs, kernel.run([(f, p.src) for f, p in progs.items()])))
    rows = [r for r in SYNTAX + KNOWN if kernel.name in r.kernels]
    counts = {"assets": len(progs), "named": 0, "inlined": 0, "left out": 0,
              "shapes that do not compile": sum(
                  isinstance(v, str) for r in base.values() for v in r.values())}
    work = []
    for f, p in progs.items():
        picks = [lambda: False, lambda: True] if full else [lambda: rng.random() < 0.5]
        for pick in picks:
            keep = []
            for s in p.naming_sites(pick):
                if any(r.match(s) for r in rows):
                    counts["left out"] += 1
                else:
                    keep.append(s)
            for layer in layers(keep + p.inline_sites(), rng, 10 ** 6 if full else depth):
                work.append((f, layer))
                for s in layer:
                    counts["inlined" if s.let else "named"] += 1
    # a work item: (path, sites, the failed mutant that it is one half of)
    fails, work = [], [(f, sites, None) for f, sites in work]
    while work:
        res = kernel.run([(f, progs[f].rewrite(sites)) for f, sites, _ in work])
        again, halves = [], {}
        for (f, sites, whole), new in zip(work, res):
            why = verdict(base[f], new)
            if whole:
                halves.setdefault(id(whole), [whole, False])[1] |= bool(why)
            if why and len(sites) == 1:
                fails.append((f, sites, why))
            elif why:
                half, whole = len(sites) // 2, (f, sites, why)
                again += [(f, sites[:half], whole), (f, sites[half:], whole)]
        # only the two halves together fail
        fails += [whole for whole, failed in halves.values() if not failed]
        work = again
    return fails, counts


def main(argv=None):
    argv = sys.argv[1:] if argv is None else argv
    opts = dict(a.lstrip("-").partition("=")[::2] for a in argv)
    seed = int(opts["seed"]) if "seed" in opts else test_order.seed() or 0
    full = "full" in opts
    t0 = time.time()
    if "rust" in opts:
        from grammar_freeze import rust_bin
        binary = rust_bin.resolve(os.path.join(REPO, rust_bin.DEFAULT_BIN))
        if not binary:
            print("no Rust binary: build aitna-cli, or set AITNA_RUST_BIN")
            return 2
        rust_bin.assert_fresh(binary, "the naming law")
        kernel, depth = RustKernel(binary), 2
    else:
        kernel, depth = PythonKernel(), 1
    how = "--full" if full else f"--seed={seed}"
    print(f"NAMING LAW: {kernel.name}, {how}", flush=True)
    bad = check_rows(kernel) + check_pairs(kernel)
    fails, counts = sweep(kernel, seed, full, set(filter(None, opts.get("asset", "").split(","))),
                          depth)
    for f, sites, why in fails:
        bad.append(f"{f} ({sites[0].shape or 'file scope'}): {why}" + "".join(
            f"\n    {' > '.join(s.path)}: `{show(s.text)}` "
            + ("in place of its `let`" if s.let else "as a `let`") for s in sites[:8]))
    if not opts.get("asset") and counts["named"] < 5000:
        bad.append(f"the sweep went empty: {counts}")
    for b in bad:
        print("  ✗", b)
    print(f"  {', '.join(f'{v} {k}' for k, v in counts.items())}; {len(SYNTAX)} syntax rows, "
          f"{len(KNOWN)} known defects, {len(HOLDS)} pairs; {time.time() - t0:.0f} s")
    print(f"naming law ({kernel.name}): " + ("PASS" if not bad else
          f"{len(bad)} FAILED — replay with {how}"))
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
