"""A `param` that picks a named thing: `param handle: Solid in <knob, lever> = knob`.

The meaning is SUBSTITUTION (DECISIONS.md, 2026-12-30): a build with the option `v` is the
program in which the param is `v`. This module does that substitution on the AST, before the
checker and the evaluator read the program, so no later stage knows a pick:

- In each shape, each read of a pick becomes the chosen option. The `param` statement stays,
  because it is the interface of the shape (`shape_params` reads the names from it).
- An instance of a shape with picks names a VARIANT: `drawer(handle: lever, w: 2)` becomes
  `drawer‹1›(w: 2)`, and the file gets the shape `drawer‹1›`, which has no pick. The number
  is the place of the option in the choice set, one for each pick. `plain` removes it again
  from a message or a wire id. No source can write such a name.
- An imported file gets the variants that the importing files name. The elaborated `import`
  statement carries its elaborated module (`modules.load_import`).

`prepare` is the entry of a build, and `plan` is the entry of the checker, which checks each
option. The Rust twin is `rust/aitna-core/src/picks.rs`. The two files keep the same rules,
the same messages and the same order."""
from __future__ import annotations

import copy
import os
import re
from typing import Dict, List, Optional, Tuple

from . import ast as A
from . import exact
from . import instancing
from . import level
from . import modules as _modules
from . import vocab

KINDS = {k.lower(): k for k in ("Material", "Vec3", "Solid", "Shape")}
_MARK = re.compile("‹[0-9,]*›")


class PickError(ValueError):
    """A value that a caller gives for a pick, and that is not an option."""


def plain(text: str) -> str:
    """`text` with the name of each variant changed back to the name of its shape."""
    return _MARK.sub("", text) if "‹" in text else text


def is_variant(name: str) -> bool:
    """Is `name` the name of a variant? A list of the shapes of a file leaves it out."""
    return "‹" in name


def kind_of(st) -> Optional[str]:
    """`Material`, `Vec3`, `Solid` or `Shape` if `st` is a param that picks, else None."""
    return KINDS.get(st.kind.lower()) if isinstance(st, A.ParamStmt) else None


# ------------------------------------------------------------ the name of an option
def text_of(e) -> Optional[str]:
    """The name of an option: its text. None when the expression has no short text."""
    if isinstance(e, A.Name):
        return e.id
    if isinstance(e, A.Num):
        return e.text
    if isinstance(e, A.Str):
        return f'"{e.val}"'
    if isinstance(e, A.FieldAcc):
        b = text_of(e.base)
        return None if b is None else f"{b}.{e.name}"
    if isinstance(e, A.Unary):
        x = text_of(e.operand)
        if x is None:
            return None
        if isinstance(e.operand, A.Bin):
            x = f"({x})"
        return x + e.op if e.op in vocab.UNIT_OPS else ("-" if e.op == "neg" else e.op) + x
    if isinstance(e, A.Bin):
        out = []
        for side in (e.left, e.right):
            x = text_of(side)
            if x is None:
                return None
            out.append(f"({x})" if isinstance(side, A.Bin) else x)
        return f"{out[0]} {e.op} {out[1]}"
    if isinstance(e, (A.VecLit, A.ListLit)):
        xs = [text_of(x) for x in e.items]
        if None in xs:
            return None
        return ("({})" if isinstance(e, A.VecLit) else "[{}]").format(", ".join(xs))
    if isinstance(e, A.Call) and not e.blocks and not e.clause_expr:
        head, pos = _head_args(e)
        xs = [text_of(x) for x in pos] + [
            None if (t := text_of(v)) is None else f"{k}: {t}" for k, v in e.named.items()]
        if head is None or None in xs:
            return None
        return f"{head}({', '.join(xs)})"
    return None


def _head_args(e: A.Call) -> Tuple[Optional[str], list]:
    """The text of the head of a call, and its positional arguments."""
    if e.head == "@apply":
        return text_of(e.pos[0]) if e.pos else None, list(e.pos[1:])
    return e.head, list(e.pos)


def _named(e) -> bool:
    """A name, a member or a call has a name of its own; a literal has none."""
    return isinstance(e, (A.Name, A.FieldAcc, A.Call)) and text_of(e) is not None


# ------------------------------------------------------------ the picks of a shape
class Pick:
    """One pick of a shape. `options` holds `(name, expression, usable)`."""

    def __init__(self, st: A.ParamStmt, index: int):
        self.st, self.name, self.kind, self.index = st, st.name, kind_of(st), index
        self.options: List[Tuple[str, A.Node, bool]] = []
        items = st.domain.items if isinstance(st.domain, A.ChoiceSet) else []
        seen = set()
        for it in items:
            t = text_of(it) if _named(it) else None
            self.options.append((t or "", it, t is not None and t not in seen))
            seen.add(t)
        self.default = 0
        self.used = False           # a statement of the shape reads it
        self.ports: List[tuple] = []    # `(port, the text that reads it, node)`

    def settle(self):
        """Choose the default: the option it names, else the first usable one."""
        t = text_of(self.st.default) if self.st.default is not None else None
        ok = [i for i, o in enumerate(self.options) if o[2]]
        self.default = next((i for i in ok if self.options[i][0] == t), ok[0] if ok else None)

    def names(self) -> List[str]:
        return [n for n, _, ok in self.options if ok]

    def listed(self) -> str:
        return ", ".join(f"`{n}`" for n in self.names())

    def find(self, name: Optional[str]) -> Optional[int]:
        return next((i for i, o in enumerate(self.options) if o[2] and o[0] == name), None)


def _params(sd: A.ShapeDef) -> List[A.ParamStmt]:
    return [s for s in sd.body if isinstance(s, A.ParamStmt)]


def has_picks(nodes) -> bool:
    return any(kind_of(s) for n in nodes if isinstance(n, A.ShapeDef) for s in n.body)


def meta(st: A.ParamStmt) -> dict:
    """The record of a pick in the interface of a shape (`AssetIR.params`)."""
    p = Pick(st, 0)
    p.settle()
    return {"kind": p.kind, "domain": None,
            "default": None if p.default is None else p.options[p.default][0],
            "options": p.names()}


# ------------------------------------------------------------ a scoped rewrite
def _binds(stmts) -> set:
    """The names that a list of statements declares."""
    return {s.name for s in stmts if isinstance(s, (
        A.LetStmt, A.FnStmt, A.ParamStmt, A.PartStmt, A.AnchorStmt, A.SurfaceStmt))}


class _Walk:
    """A copy of an expression or a statement, with the names of the inner scopes in hand.
    A subclass answers for a `Name` and a `Call`, and gives None to copy the node."""

    def leaf(self, e, bound):
        return None

    def go(self, n, bound=frozenset()):
        if not isinstance(n, A.Node):
            return n
        got = self.leaf(n, bound)
        if got is not None:
            return got
        inner = bound
        if isinstance(n, (A.Closure, A.FnStmt)):
            inner = bound | {p for p, _ in n.params}
        elif isinstance(n, A.Block):
            inner = bound | _binds(n.stmts)
        return self.kids(n, inner)

    def kids(self, n, bound):
        new = copy.copy(n)
        for mark in ("in_plane", "open_path"):      # `level.mark` writes them again
            new.__dict__.pop(mark, None)
        for f in n.__dataclass_fields__:
            v = getattr(n, f)
            if isinstance(v, A.Node):
                setattr(new, f, self.go(v, bound))
            elif isinstance(v, list):
                setattr(new, f, [self.go(x, bound) for x in v])
            elif isinstance(v, dict):
                setattr(new, f, {k: self.go(x, bound) for k, x in v.items()})
        return new


def _free(e) -> set:
    """The names that `e` reads, call heads included."""
    out = set()

    class Free(_Walk):
        def leaf(self, n, bound):
            if isinstance(n, A.Name) and n.id not in bound:
                out.add(n.id)
            if isinstance(n, A.Call) and n.head != "@apply" and n.head not in bound:
                out.add(n.head)
            return None

    Free().go(e)
    return out


def _at(e, use):
    """The option `e` at the place that reads the pick. A name takes the position of the
    read. A call keeps its own, because its arguments are written in the choice set."""
    if isinstance(e, A.Call):
        return _Walk().go(e)
    new = copy.copy(e)
    new.line, new.col, new.end_line, new.end_col = use.line, use.col, use.end_line, use.end_col
    if isinstance(e, A.FieldAcc):
        new.base = _at(e.base, use)
    return new


def use_name(pick: str) -> str:
    """The `let` that holds the option of a pick, away from the local names. `plain` gives
    the name of the pick again."""
    return f"{pick}‹›"


class _Subst(_Walk):
    """Put the chosen option in the place of each pick. `chosen` maps the name of a pick to
    `(option name, expression)`."""

    def __init__(self, chosen, report):
        self.chosen, self.report = chosen, report
        self.kept: Dict[str, A.Node] = {}       # pick -> the option that a local name would hide

    def _take(self, name, use, bound):
        """The option in the place of the read. A binder can have a name that the option reads,
        and the option must keep its meaning. It then gets a `let` of its own in the shape
        (`body`), with a name that no source can write."""
        e = self.chosen[name][1]
        if _free(e) & bound:
            self.kept[name] = e
            return A.Name(use.line, use.col, use_name(name), end_line=use.end_line, end_col=use.end_col)
        return _at(e, use)

    def leaf(self, n, bound):
        if isinstance(n, A.ParamStmt) and kind_of(n):
            return n
        if isinstance(n, A.Name) and n.id in self.chosen and n.id not in bound:
            return self._take(n.id, n, bound)
        if isinstance(n, A.Call) and n.head in self.chosen and n.head not in bound \
                and n.head not in vocab.OPERATOR_HEADS:
            opt, e = self.chosen[n.head]
            if isinstance(e, A.Call):
                self.report("E-CALL", f"`{n.head}(…)`: the option `{opt}` already has its "
                            f"arguments. Write `{n.head}` without arguments, or put the "
                            f"arguments in the choice set (§11)", n)
                return _at(e, n)
            if v := sorted(_free(e) & bound):
                self.report("E-BIND", f"`{n.head}(…)` calls the option `{opt}` at a place where `{v[0]}` "
                            f"names a local value. Give the local value another name (§11)", n)
                return self.kids(n, bound)
            e = _at(e, n)
            new = self.kids(n, bound)
            if isinstance(e, A.Name):
                new.head = e.id
            else:
                new.head, new.pos = "@apply", [e] + new.pos
            return new
        return None


class _Variants(_Walk):
    """Name the variant that each instance of a shape with picks builds."""

    def __init__(self, file: "_File", sd=None):
        self.file, self.sd = file, sd       # the shape that the walk is in, or None

    def _target(self, alias, name, bound):
        """`(file, shape)` that a reference names, when that shape has picks."""
        root = name if alias is None else alias
        if root in bound:
            return None
        f = self.file if alias is None else self.file.imports.get(alias)
        return f if f is not None and f.picks.get(name) else None

    def leaf(self, n, bound):
        if isinstance(n, A.ParamStmt) and kind_of(n):
            return n
        if isinstance(n, A.Name):
            f = self._target(None, n.id, bound)
            if f is None:
                return None
            new = copy.copy(n)
            new.id = f.demand(n.id, {})
            return new
        if isinstance(n, A.FieldAcc) and isinstance(n.base, A.Name):
            f = self._target(n.base.id, n.name, bound)
            if f is None:
                return None
            new = copy.copy(n)
            new.name = f.demand(n.name, {})
            return new
        if isinstance(n, A.Call):
            member = n.pos[0] if n.head == "@apply" and n.pos else None
            if isinstance(member, A.FieldAcc) and isinstance(member.base, A.Name):
                alias, name, skip = member.base.id, member.name, 1
            elif n.head != "@apply":
                alias, name, skip = None, n.head, 0
            else:
                return None
            f = self._target(alias, name, bound)
            if f is None:
                return None
            key, pos, named = self._pull(f, alias, name, n.pos[skip:], n.named, bound, n)
            new = copy.copy(n)
            new.pos = [self.go(x, bound) for x in pos]
            new.named = {k: self.go(v, bound) for k, v in named.items()}
            new.blocks = {k: self.go(v, bound) for k, v in n.blocks.items()}
            new.clause_expr = {k: self.go(v, bound) for k, v in n.clause_expr.items()}
            if skip:
                m = copy.copy(member)
                m.name = f.demand(name, key)
                new.pos = [m] + new.pos
            else:
                new.head = f.demand(name, key)
            return new
        return None

    def _pull(self, f, alias, shape, pos, named, bound, call):
        """Take the arguments of the picks out of a call."""
        chosen, keep, named = {}, [], dict(named)
        picks = {p.index: p for p in f.picks[shape]}
        for i, e in enumerate(pos):
            if i not in picks:
                keep.append(e)
            elif picks[i].name not in named:
                self._choose(f, chosen, picks[i], e, alias, shape, bound)
            else:
                self.file.report("E-ARG", f"`{shape}` gets '{picks[i].name}' two times. "
                                 f"Give it once (§11)", call)
        for p in f.picks[shape]:
            if p.name in named:
                self._choose(f, chosen, p, named.pop(p.name), alias, shape, bound)
        return chosen, keep, named

    def _choose(self, f, chosen, p, e, alias, shape, bound):
        """The argument `e` names an option of the shape that the call builds. An importer
        can also write the member: `cab.lever` is the option `lever` of a shape in `cab`."""
        t = text_of(e)
        said = f"`{t}`" if t is not None else "this value"
        # a binder has no value that the text shows; a name of the shape or of the file has one
        binders = bound - (_binds(self.sd.body) if self.sd is not None else set())
        i = None if _free(e) & binders else p.find(t)
        if i is not None:
            other = next((n for n in sorted(_free(e)) if self._two_things(f, alias, shape, n)), None)
            if other is not None:
                fix = (f"Write `{alias}.{t}` for the option" if alias is not None else
                       "Give one of the two another name")
                self.file.report("E-CONSTR", f"`{shape}({p.name}: …)`: {said} is an option of '{p.name}', and "
                                 f"`{other}` names another thing here. {fix} (§11)", e)
                return
        elif alias is not None and alias not in bound and t is not None and t.startswith(alias + "."):
            i = p.find(t[len(alias) + 1:])
        if i is not None:
            chosen[p.name] = i
        elif p.names():
            self.file.report("E-CONSTR", f"`{shape}({p.name}: …)`: {said} is not an option of "
                             f"'{p.name}'. A pick takes the name of one of its options: "
                             f"{p.listed()} (§11)", e)

    def _two_things(self, f, alias, shape, name) -> bool:
        """Does `name` have a value here that is not its value in the shape that the call
        builds? A name with no value here can only be the option."""
        here = _origin(self.file, self.sd, name)
        return here is not None and here != _origin(f, f.shapes[shape], name)


def _origin(f: "_File", sd, name):
    """Where the value of `name` is written: `(file, statement)`. It goes through a `let` that
    gives another name to a value. None for a name with no value."""
    for _ in range(32):
        st = _local(sd, name)
        if st is None:
            st, sd = next((n for n in f.nodes if getattr(n, "name", None) == name), None), None
        if st is None:
            return None
        e = st.expr if isinstance(st, A.LetStmt) else None
        if isinstance(e, A.Name):
            name = e.id
        elif isinstance(e, A.FieldAcc) and isinstance(e.base, A.Name) and e.base.id in f.imports \
                and _local(sd, e.base.id) is None:
            f, sd, name = f.imports[e.base.id], None, e.name
        else:
            break
    return id(f), st.line, st.col


# ------------------------------------------------------------ the files of a program
def _formula_picks(sd, st, picks) -> bool:
    """Does the formula of the joint `st` read a pick, also through the range of a param? Then
    no one option gives the range of the joint (AF-433)."""
    if not isinstance(st, A.JointStmt) or st.dof_expr is None:
        return False
    names = _reach(sd, st.dof_expr)
    for s in sd.body:
        if isinstance(s, A.ParamStmt) and s.name in names and isinstance(s.domain, A.Range):
            names |= _reach(sd, s.domain)
    return any(p.name in names for p in picks)


class _File:
    def __init__(self, nodes, path=None):
        self.nodes, self.path = nodes, path
        self.imports: Dict[str, "_File"] = {}
        self.shapes = {n.name: n for n in nodes if isinstance(n, A.ShapeDef)}
        self.picks: Dict[str, List[Pick]] = {}
        self.units: Dict[str, set] = {}     # shape -> the names that hold a pick
        self.diags: List[tuple] = []        # (code, message, node, shape name)
        self._shape = None
        self.wanted: Dict[str, tuple] = {}  # variant name -> (shape, {pick: option index})
        self.variants: Dict[str, A.ShapeDef] = {}
        self.module = None
        for name, sd in self.shapes.items():
            ps = [Pick(s, i) for i, s in enumerate(_params(sd)) if kind_of(s)]
            if ps:
                self.picks[name] = ps
                self._check(sd, ps)

    def report(self, code, msg, node):
        row = (code, plain(msg), node, self._shape)
        if not any(r[:2] == row[:2] and (r[2].line, r[2].col) == (node.line, node.col)
                   for r in self.diags):
            self.diags.append(row)

    # ---- the rules that the program text shows
    def _check(self, sd, ps):
        self._shape = sd.name
        for p in ps:
            self._check_set(sd, p)
        for p in ps:
            p.settle()
            self._check_default(p)
        uses = _Uses(self, sd, {p.name: p for p in ps})
        self.units[sd.name] = set(uses.units)
        for st in sd.body:
            uses.go(st)
        for p in ps:
            self._check_ports(sd, p)
        self._shape = None

    def _check_set(self, sd, p):
        n, st = p.name, p.st
        if not isinstance(st.domain, A.ChoiceSet) or not st.domain.items:
            self.report("E-DELIM", f"param '{n}' picks a {p.kind}, so it needs a choice set of "
                        f"names: `param {n}: {p.kind} in <a, b> = a` (§11)", st)
            return
        seen = set()
        for i, (name, e, ok) in enumerate(p.options):
            if not name:
                self.report("E-CONSTR", f"param '{n}': option {i + 1} has no name. Give it one "
                            f"with `let`, and write that name in the choice set (§11)", e)
            elif not ok:
                self.report("E-CONSTR", f"param '{n}' has two options with the name `{name}`. "
                            f"Remove one, or give one another name with `let` (§11)", e)
            elif n in _reach(sd, e):
                self.report("E-CONSTR", f"param '{n}': the option `{name}` reads '{n}', so the "
                            f"pick depends on itself. Write the option without '{n}' (§11)", e)
                p.options[i] = (name, e, False)

    def _check_default(self, p):
        st, ok = p.st, p.names()
        if not ok:
            return
        if st.default is None:
            self.report("E-CONSTR", f"param '{p.name}' has no default. Write one of its "
                        f"options after the choice set: `= {ok[0]}` (§11)", st)
            return
        t = text_of(st.default)
        if p.find(t) is None:
            said = f"`{t}`" if t is not None else "this value"
            self.report("E-CONSTR", f"param '{p.name}': the default {said} is not one of its "
                        f"options: {p.listed()}. Write one of these names, or add it to the "
                        f"choice set (§11)", st)

    def _check_ports(self, sd, p):
        """Each option has each port that the shape reads."""
        for name, e, ok in p.options:
            has = _ports(self, sd, e) if ok and p.ports else None
            told = set()
            for port, said, node in p.ports if has is not None else ():
                if port in has or port in told:
                    continue
                told.add(port)
                list_ = ", ".join(f"`{x}`" for x in has) or "none"
                self.report("E-PORT-MISSING", f"param '{p.name}': the option `{name}` has no "
                            f"port `{port}`, and `{said}` reads it. The ports of `{name}`: "
                            f"{list_}. Add `anchor {port} = …` to its shape, or take the option "
                            f"out of the choice set (§11)", node)

    # ---- the elaboration
    def demand(self, shape, chosen) -> str:
        """The name of the variant of `shape` with the options `chosen`."""
        full = {p.name: chosen.get(p.name, p.default) for p in self.picks[shape]}
        name = f"{shape}‹{','.join('' if i is None else str(i) for i in full.values())}›"
        self.wanted.setdefault(name, (shape, full))
        return name

    def body(self, shape, chosen, name=None) -> A.ShapeDef:
        """The shape with the options `chosen`. With a `name` it is a variant, and it has no
        pick in its interface."""
        self._shape = shape
        sd, picks = self.shapes[shape], self.picks.get(shape, [])
        stmts = sd.body
        if picks:
            opts = _settled(picks, chosen, self.report)
            subst = _Subst(opts, self.report)
            read = [_formula_picks(sd, st, picks) for st in stmts]
            stmts = [subst.go(st) for st in stmts]
            for i in (i for i, r in enumerate(read) if r):
                stmts[i] = copy.copy(stmts[i])
                stmts[i].picked = True
            stmts += [A.LetStmt(e.line, e.col, name=use_name(n), expr=_Walk().go(e),
                                end_line=e.end_line, end_col=e.end_col) for n, e in subst.kept.items()]
        if name is not None:
            stmts = [st for st in stmts if not kind_of(st)]
        bound = frozenset(_binds(sd.body))
        walk = _Variants(self, sd)
        new = copy.copy(sd)
        new.body = [walk.go(st, bound) for st in stmts]
        new.name = name or sd.name
        self._shape = None
        return new

    def option(self, shape, pick: Pick, i, chosen):
        """The option `i` of `pick`, as an expression in the scope of the shape."""
        opts = _settled(self.picks[shape], {**chosen, pick.name: i}, lambda *a: None)
        e = _Walk().go(opts[pick.name][1]) if pick.name in opts else None
        return None if e is None else _Variants(self).go(e, frozenset(_binds(self.shapes[shape].body)))

    def finish(self):
        """Build each variant that a program names. A variant can name others."""
        done = 0
        while done < len(self.wanted):
            name = list(self.wanted)[done]
            shape, chosen = self.wanted[name]
            self.variants[name] = self.body(shape, chosen, name)
            done += 1

    def defaults(self, shape):
        return {p.name: p.default for p in self.picks.get(shape, [])}

    def variant_text(self, name) -> str:
        """The options of a variant that are not the defaults, for a message."""
        shape, chosen = self.wanted[name]
        said = [f"`{p.name}` = `{p.options[chosen[p.name]][0]}`" for p in self.picks[shape]
                if chosen[p.name] is not None and chosen[p.name] != p.default]
        return " and ".join(said)

    def assemble(self, nodes):
        """`nodes` with the variants, and with each import bound to its elaborated module."""
        # A caller with no name takes the first or the last shape, so a variant is neither.
        shapes = [i for i, n in enumerate(nodes) if isinstance(n, A.ShapeDef)]
        at = 0 if not shapes else shapes[0] + (len(shapes) > 1)
        out = []
        for n in [*nodes[:at], *self.variants.values(), *nodes[at:]]:
            if isinstance(n, A.ImportStmt):
                child = self.imports.get(_modules.alias_of(n))
                if child is not None:
                    n = copy.copy(n)
                    n._module = child.module
            out.append(n)
        return level.mark(out)


def _settled(picks, chosen, report):
    """`{pick: (option name, expression)}` with each pick inside an option replaced too."""
    out: Dict[str, tuple] = {}
    by = {p.name: p for p in picks}

    def settle(name):
        p = by[name]
        i = chosen.get(name, p.default)
        if i is None or name in out:
            return
        opt, e, _ = p.options[i]
        for other in sorted(_free(e) & set(by) - {name}):
            settle(other)
        out[name] = (opt, _Subst({k: v for k, v in out.items() if k != name}, report).go(e))

    for p in picks:
        settle(p.name)
    return out


# the members that a value has without a port (`f.up`, `ribbon.front`, `p.x`)
_FIELDS = {"front", "back", "x", "y", "z", "origin", "pos", "normal", "axis", "up", "right"}


def _ports(f: _File, sd, e, depth=0, kind=A.AnchorStmt, path=()) -> Optional[List[str]]:
    """The ports of the instance that `e` builds, in their order, with no port for plain
    geometry. None when the text does not show what `e` builds. With `kind=A.PartStmt` they
    are the parts, and an array has the parts of its copies. `path` goes down to a part of a
    part first: `("inner",)` gives the parts of the part `inner`."""
    if depth > 32:
        return None
    e = instancing.peel_transforms(e)
    if isinstance(e, A.Bin):        # `a - b` can be a vector
        return [] if e.op in ("∪", "∩", "∖") else None
    head = e.right if isinstance(e, A.Pipe) else e
    head = getattr(head, "head", getattr(head, "id", None)) if head is not e or isinstance(e, A.Call) else None
    if kind is A.PartStmt and head in _ONE_PIECE and _local(sd, head) is None:
        return []
    if kind is A.PartStmt and isinstance(e, A.Pipe) and head in _EACH_PIECE and _local(sd, head) is None:
        return _ports(f, sd, e.left, depth + 1, kind, path)
    if isinstance(e, A.Call) and e.head in _ARRAYS and kind is A.PartStmt and "of" in e.blocks:
        sd, e = _copy_of(sd, e.blocks["of"])
        return None if e is None else _ports(f, sd, e, depth + 1, kind, path)
    if isinstance(e, A.Call) and e.head == "@apply":
        e = e.pos[0] if e.pos else None
    if isinstance(e, A.FieldAcc) and isinstance(e.base, A.Name):
        g = f.imports.get(e.base.id)
        return None if g is None or _local(sd, e.base.id) \
            else _ports_named(g, None, e.name, depth, kind, path)
    name = e.id if isinstance(e, A.Name) else e.head if isinstance(e, A.Call) else None
    if name is None:
        return None
    got = _ports_named(f, sd, name, depth, kind, path)
    if got is None and isinstance(e, A.Call) and vocab.prim_kind(name):
        return []
    return got


# these make one body of what they read, so the result has no parts
_ONE_PIECE = ("extrude", "thicken", "revolve", "shell", "bend")
# these change each part and keep its name
_EACH_PIECE = ("bevel", "round", "offset", "double_sided")
_ARRAYS = ("grid", "linear", "ring", "radial", "place", "map", "mirror", "scatter")


def _copy_of(sd, body):
    """`(scope, expression)` of one copy of an array; the expression is None for a body with
    statements and for a list of variants."""
    if isinstance(body, A.Closure):
        sd = A.ShapeDef(body=[A.ParamStmt(name=p) for p, _ in body.params]
                        + (sd.body if sd else []))
        body = body.body
    if isinstance(body, A.Block):
        body = body.result if not body.stmts else None
    return sd, None if isinstance(body, A.ListLit) else body


def _local(sd, name):
    """The statement of the shape that declares `name`."""
    return next((s for s in sd.body if getattr(s, "name", None) == name), None) if sd else None


def _ports_named(f: _File, sd, name, depth, kind=A.AnchorStmt, path=()):
    st, scope = _local(sd, name), sd
    if st is None:
        st, scope = next((n for n in f.nodes if getattr(n, "name", None) == name), None), None
    if isinstance(st, A.ShapeDef):
        if path:
            part = _local(st, path[0])
            return _ports(f, st, part.expr, depth + 1, kind, path[1:]) \
                if isinstance(part, A.PartStmt) else None
        return [s.name for s in st.body if isinstance(s, kind)]
    if isinstance(st, (A.LetStmt, A.PartStmt)):
        return _ports(f, scope, st.expr, depth + 1, kind, path)
    if isinstance(st, A.FnStmt):
        inner = A.ShapeDef(body=[A.ParamStmt(name=p) for p, _ in st.params]
                           + (scope.body if scope else []))
        return _ports(f, inner, st.body, depth + 1, kind, path)
    return None


def member_parts(nodes, imports, sd, name, path=()) -> Optional[List[str]]:
    """The parts that `finish <name>.<path>.part` can name, or None when the text does not show
    them."""
    f = _File([])
    f.nodes, f.imports = nodes, imports
    st = _local(sd, name)
    return _ports(f, sd, st.expr, kind=A.PartStmt, path=path) if isinstance(st, A.PartStmt) else None


def member_text(name, member, has) -> str:
    if not has:
        return (f"`finish {name}.{member}`: '{name}' is one piece, and it has no part `{member}`. "
                f"Write `finish {name}`, or select a face: `finish (planar(normal: (0, 0, 1)) on "
                f"{name})` (§10)")
    return (f"`finish {name}.{member}`: '{name}' has no part `{member}`. Its parts: "
            f"{', '.join(f'`{x}`' for x in has)} (§10)")


_FACES = ("faces", "caps")       # the selectors that take the solid as an argument


def missing_ports(nodes, imports, sd, picked, roles):
    """`(message, node)` for each `inst.port` in a value of `sd` that `inst` does not have.
    `picked` are the names that hold a pick, and `roles` the sides and the edges that a
    surface names."""
    f = _File([])
    f.nodes, f.imports = nodes, imports
    held = {s.name: s.expr for s in sd.body if isinstance(s, (A.LetStmt, A.PartStmt))}
    out = []
    painted = {}        # a name for `finish t`, which has no other use: `let t = p.body`, or a face of it

    class Reads(_Walk):
        def leaf(self, n, bound):
            if isinstance(n, A.Name) and n.id in painted and n.id not in bound:
                out.append(painted[n.id])
            if not (isinstance(n, A.FieldAcc) and isinstance(n.base, A.Name)):
                return
            name, port = n.base.id, n.name
            if name not in held or name in bound or name in picked or port in roles:
                return
            has = _ports(f, sd, held[name])
            if has is not None and port not in has:
                out.append((port_text(name, port, has), n))

    def seat(subject, by):      # a port of another part is E-PORT-SUBJECT
        other = isinstance(by, A.FieldAcc) and isinstance(by.base, A.Name) \
            and not (isinstance(subject, A.Name) and subject.id == by.base.id)
        return None if other else by

    def entries(e):             # `let t = [p.lid, p.base]`, the list of a `finish`
        return e.items if isinstance(e, A.ListLit) else [e]

    def faced(e):               # `planar(…) on p.body` and `faces(p.body, …)`: the finish reads `p.body`
        for _ in range(16):
            if isinstance(e, A.At):                 # a mark, `disc(r) on S @ (u, v)`
                e = e.base
            elif isinstance(e, A.Call) and e.clause_expr.get("on") is not None:
                e = e.clause_expr["on"]
            elif isinstance(e, A.Call) and e.head in _FACES and e.pos:
                e = e.pos[0]
            elif isinstance(e, A.FieldAcc) and isinstance(e.base, A.FieldAcc):
                e = e.base                          # `p.inner.lid` reads `p.inner` first
            else:
                break
        return e

    names = {s.name: s.expr for s in sd.body if isinstance(s, (A.LetStmt, A.SurfaceStmt))}
    for own, value in names.items():
        for e in map(faced, entries(value)):
            if not (isinstance(e, A.FieldAcc) and isinstance(e.base, A.Name)):
                continue
            name, member = e.base.id, e.name
            has = _ports(f, sd, held[name]) if name in held and name not in picked else None
            if has is not None and member not in has \
                    and member in (_ports(f, sd, held[name], kind=A.PartStmt) or ()):
                painted.setdefault(own, (port_text(name, member, has), e))
    more = True
    while more:                 # `let u = t`, in any order
        more = {n: painted[x.id] for n, e in names.items() if n not in painted
                for x in map(faced, entries(e))
                for x in [x.base if isinstance(x, A.FieldAcc) else x]       # `t.lid`
                if isinstance(x, A.Name) and x.id in painted}
        painted.update(more)
    for st in sd.body:
        if isinstance(st, (A.LetStmt, A.SurfaceStmt)) and st.name in painted:
            continue
        for e in (st.to, seat(st.shape, st.by), st.at, st.roll) if isinstance(st, A.AttachStmt) \
                else (st.to, seat(st.of, st.by), st.dof_expr) if isinstance(st, A.JointStmt) \
                else (st.target,) if isinstance(st, A.ReliefStmt) \
                else (st,) if isinstance(st, (A.LetStmt, A.PartStmt, A.AnchorStmt, A.SurfaceStmt,
                                              A.FnStmt)) else ():
            Reads().go(e)
    return out


def port_text(name, port, has) -> str:
    if not has:
        return (f"`{name}.{port}`: '{name}' has no ports. Select a place on it instead, for "
                f"example `(planar(normal: (0, 0, 1)) on {name}) @ center`, or build it from a "
                f"shape with `anchor {port} = …` (§10)")
    return (f"`{name}.{port}`: '{name}' has no port `{port}`. Its ports: "
            f"{', '.join(f'`{x}`' for x in has)}. Read one of these, or add `anchor {port} = …` "
            f"to its shape (§10)")


def _reach(sd, e) -> set:
    """Each name that `e` reads in the shape, through its bindings and the options of its
    picks."""
    defs = {}
    for s in sd.body:
        if isinstance(s, (A.LetStmt, A.PartStmt, A.AnchorStmt, A.SurfaceStmt)):
            defs[s.name] = [s.expr]
        elif isinstance(s, A.FnStmt):
            defs[s.name] = [s]
        elif kind_of(s) and isinstance(s.domain, A.ChoiceSet):
            defs[s.name] = list(s.domain.items)
    out, todo = set(), [e]
    while todo:
        for n in _free(todo.pop()) - out:
            out.add(n)
            todo += defs.get(n, [])
    return out


class _Uses(_Walk):
    """What the shape does with its picks: the reads, the ports, and `animate`, which has no
    meaning for a pick. Each other use is legal when it is legal for the option."""

    def __init__(self, file, sd, picks):
        self.file, self.picks = file, picks
        self.units = {p: p for p in picks}      # a part or a `let` that holds a pick
        defs = {s.name: s.expr for s in sd.body if isinstance(s, (A.LetStmt, A.PartStmt))}
        for name, e in defs.items():
            seen = {name}
            while isinstance(e := instancing.peel_transforms(e), A.Name) and e.id not in seen:
                if e.id in picks:
                    self.units[name] = e.id
                    break
                seen.add(e.id)
                e = defs.get(e.id)

    def leaf(self, n, bound):
        if isinstance(n, A.ParamStmt) and kind_of(n):
            return n
        read = n.id if isinstance(n, A.Name) else n.head if isinstance(n, A.Call) else None
        if read in self.picks and read not in bound:
            self.picks[read].used = True
        if isinstance(n, A.FieldAcc) and isinstance(n.base, A.Name) \
                and n.base.id in self.units and n.base.id not in bound and n.name not in _FIELDS:
            self.picks[self.units[n.base.id]].ports.append((n.name, text_of(n), n))
        if isinstance(n, (A.AttachStmt, A.JointStmt)) and isinstance(n.by, A.Name):
            subject = n.shape if isinstance(n, A.AttachStmt) else n.of
            if isinstance(subject, A.Name) and subject.id in self.units:
                self.picks[self.units[subject.id]].ports.append((n.by.id, f"by: {n.by.id}", n.by))
        if isinstance(n, A.AnimateStmt) and n.name in self.picks:
            self.file.report("E-ANIM", f"animate '{n.name}': a pick has no value between two "
                             f"options, so it cannot move. Animate a joint or a number param, "
                             f"and set '{n.name}' for each build (§11)", n)
        return None


# ------------------------------------------------------------ the entries
def _graph(nodes, base_dir, cache):
    """The `_File` of the program and of each file that it imports, the importers first. None
    when no file has a pick. An import that fails stays as it is: the checker reports it."""
    order: List[_File] = []
    files: Dict[str, _File] = {}

    def visit(nodes, base, path):
        f = _File(nodes, path)
        for st in nodes:
            if not isinstance(st, A.ImportStmt):
                continue
            try:
                p = _modules.resolve_path(st.path, base)
                mod = _modules.load(p, cache, [], st)
            except _modules.ImportFailure:
                continue
            if p not in files:
                files[p] = visit(mod.nodes, os.path.dirname(p), p)
            f.imports[_modules.alias_of(st)] = files[p]
        order.append(f)
        return f

    visit(nodes, base_dir, None)
    order.reverse()
    return order if any(f.picks for f in order) else None


def _finish(order):
    """Elaborate the imported files, and build their modules. The order puts each importer
    before the files that it imports, so a file knows all its variants here."""
    root = order[0]
    bases = {}
    for f in order[1:]:
        walk = _Variants(f)
        bases[f.path] = [f.body(n.name, f.defaults(n.name)) if isinstance(n, A.ShapeDef)
                         else walk.go(n) for n in f.nodes]
        f.finish()
    for f in reversed(order[1:]):
        m = _modules.Module(f.path, f.assemble(bases[f.path]))
        m.pick_file = f
        f.module = m
    return root


def _stmts(f, chosen_shape=None, chosen=None):
    walk = _Variants(f)
    return [f.body(n.name, chosen if n.name == chosen_shape else f.defaults(n.name))
            if isinstance(n, A.ShapeDef) else walk.go(n) for n in f.nodes]


def split_values(nodes, shape: Optional[str], values: Optional[dict]):
    """`(numbers, {pick: option index})` of the values that a caller sets by name."""
    sd = next((n for n in nodes if isinstance(n, A.ShapeDef) and n.name == shape), None)
    picks = {} if sd is None else {
        p.name: p for p in _File([sd]).picks.get(sd.name, [])}
    numbers, chosen = {}, {}
    for k, v in (values or {}).items():
        p = picks.get(k)
        if p is None:
            numbers[k] = v
            continue
        i = p.find(v) if isinstance(v, str) else None
        if i is None:
            raise PickError(value_error(p, v))
        chosen[k] = i
    return numbers, chosen


def _named_number(nodes, base_dir, shape: Optional[str], k: str, v):
    """The value of a param of numbers that a caller sets with a text: the name of an option
    (`size: index in <small, large>`), or a rational number (`"1/10"`), which stays as it is
    (Rust twin: `picks.rs::named_number`)."""
    sd = next((n for n in nodes if isinstance(n, A.ShapeDef) and n.name == shape), None)
    st = next((s for s in (sd.body if sd else ()) if isinstance(s, A.ParamStmt) and s.name == k), None)
    if not isinstance(v, str) or st is None:
        return v
    options = st.domain.items if isinstance(st.domain, A.ChoiceSet) else []
    e = next((e for e in options if _named(e) and text_of(e) == v), None)
    if e is not None:
        from . import exactnum
        from .bpy import evaluator
        try:
            return exactnum.param_wire(evaluator.option_value(sd, e, nodes, base_dir))
        except evaluator.EvalError as why:
            raise PickError(f"param '{k}': the option `{v}`: {why}") from None
    try:
        exact.parse_rat(v)
        return v
    except (exact.ExactError, ValueError):
        pass
    names = [text_of(e) for e in options if _named(e)]
    raise PickError(f"param '{k}' has no option `{v}`. Set it to a name: "
                    f"{', '.join(f'`{n}`' for n in names)}" if names else
                    f"param '{k}' takes a number, and `{v}` is none")


def value_error(p: Pick, v) -> str:
    said = v if isinstance(v, str) else f"{v:g}" if isinstance(v, (int, float)) else "this value"
    return (f"param '{p.name}' picks a {p.kind}, and `{said}` is not one of its options. "
            f"Set it to a name: {p.listed()}")


def prepare(nodes, base_dir=None, shape: Optional[str] = None, values: Optional[dict] = None):
    """`(program, numbers)`: the program that a build of `shape` with `values` reads, and the
    values that are not picks. A program with no pick comes back as it is."""
    numbers, chosen = split_values(nodes, shape, values)
    numbers = {k: _named_number(nodes, base_dir, shape, k, v) for k, v in numbers.items()}
    cache = {}
    order = _graph(nodes, base_dir, cache)
    if order is None:
        return fn_defaults.expand(nodes, base_dir, cache), numbers
    root = order[0]
    stmts = _stmts(root, shape, {**root.defaults(shape), **chosen})
    root.finish()
    _finish(order)
    return fn_defaults.expand(root.assemble(stmts), base_dir, cache), numbers


def other_options(nodes, shape: str, values: Optional[dict] = None) -> List[Tuple[str, str]]:
    """`(pick, option)` for each option that a build of `shape` with `values` does not have,
    one pick at a time and in the order of the source."""
    sd = next(n for n in nodes if isinstance(n, A.ShapeDef) and n.name == shape)
    out = []
    for p in _File([sd]).picks.get(shape, []):
        now = p.find((values or {}).get(p.name))
        now = p.default if now is None else now
        out += [(p.name, n) for i, (n, _e, ok) in enumerate(p.options) if ok and i != now]
    return out


def program(nodes, base_dir=None):
    """`prepare` for a build with the default of each pick."""
    return prepare(nodes, base_dir)[0]


class Run:
    """One more check of one shape: the pick `name` has the option `option`."""

    def __init__(self, shape, name, option, nodes, value):
        self.shape, self.name, self.option, self.nodes, self.value = shape, name, option, nodes, value


class Plan:
    """What the checker checks for a program with picks. `nodes` has the defaults, and each
    `Run` changes one pick of one shape."""

    def __init__(self, file, nodes, runs, values):
        self.file, self.nodes, self.runs, self.values = file, nodes, runs, values


def plan(nodes, base_dir=None, cache=None) -> Optional[Plan]:
    cache = {} if cache is None else cache
    order = _graph(nodes, base_dir, cache)
    if order is None:
        return None
    f = order[0]
    base = _stmts(f)
    values, raw = {}, []
    for shape, picks in f.picks.items():
        dflt = f.defaults(shape)
        for p in picks:
            values[shape, p.name] = f.option(shape, p, p.default, dflt) if p.default is not None else None
            for i, (opt, _e, ok) in enumerate(p.options):
                if ok and i != p.default:
                    raw.append((shape, p.name, opt, f.body(shape, {**dflt, p.name: i}),
                                f.option(shape, p, i, dflt)))
    f.finish()
    _finish(order)
    runs = [Run(shape, name, opt,
                f.assemble([sd if isinstance(n, A.ShapeDef) and n.name == shape else n for n in base]),
                value)
            for shape, name, opt, sd, value in raw]
    keys = list(values)
    said = [(k[0], values[k]) for k in keys] + [(r.shape, r.value) for r in runs]
    roots, said = fn_defaults.expand_all([f.assemble(base)] + [r.nodes for r in runs], said, base_dir,
                                         cache)
    for r, nodes, (_s, e) in zip(runs, roots[1:], said[len(keys):]):
        r.nodes, r.value = nodes, e
    return Plan(f, roots[0], runs, dict(zip(keys, (e for _s, e in said))))


from . import fn_defaults                                   # noqa: E402  (it reads this module)
