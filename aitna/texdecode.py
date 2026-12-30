"""The decode elaboration for image leaves (texture-sort plan §2.6, ruling R15).

An image leaf `texture(image: "x.png")` owns its DECODE: `srgb` reads the bytes
through the sRGB curve, `linear` reads them as data. When the author states no
`decode:`, this module infers it from the uses of the leaf in its own file.

ONE pure function, `elaborate`, takes a list of top-level statements and the
elaboration of each imported module. It returns an `Elab`:

  * `Elab.leaves`      {(line, col): Leaf}   one record per image leaf, keyed
                                              by the span of the `texture` call.
  * `Elab.diagnostics` [(code, msg, node)]   every `E-DECODE` of this file.

The rules, per leaf, in its own file:

  stated                      -> that decode              (how = "stated")
  all uses COLOUR             -> srgb                     (how = "inferred")
  all uses SCALAR             -> linear                   (how = "inferred")
  COLOUR and SCALAR uses      -> E-DECODE at the leaf
  no use in this file         -> srgb                     (how = "defaulted")

The cross-file guard: a SCALAR use, in the importing file, of an imported leaf
whose decode is "defaulted" is an `E-DECODE` in the importing file.

A USE is a position that reads a texture value:

  COLOUR  `material` `base_colour:` / `emission:`; a `finish` or relief `with:`
          value that is a Texture (the bare-texture sugar paints `base_colour`),
          and each entry of a `with: [ … ]` list.
  SCALAR  `material` `metallic:` / `roughness:` / `normal:`.

The walk is CONSERVATIVE. `visit(expr, kind)` follows a texture call, a `Name`
bound by a `let` (an alias chain included), and a qualified member of an
imported module. Any other expression records nothing: a `fn` parameter, a `fn`
call result, a list element reached by an index. A leaf reached only by those
paths has no recorded use, so it takes the default. The mixed-use error is
therefore never a false positive; it can miss a use.

An OPERATION passes the use of its node to its operands, with two exceptions.
The mask of `mix(a, b, mask: m)` is a SCALAR use of `m`, and so is the field `t`
of `smoothstep(t, lo, hi)` and `clamp(t, lo, hi)`: each of those positions reads
a scalar whatever the slot. `a` and `b` of `mix`, the field of `remap(t, lo,
hi)` and both operands of the infix `*`, `+` and `-` inherit the use of their
node. `_Walk.visit` follows an operation through a `let` alias. A number
operand records nothing.

Pure: no filesystem, no checker state. The Rust twin is
`rust/aitna-core/src/texdecode.rs`; keep the two equivalent.
"""
from __future__ import annotations

import os
from dataclasses import dataclass, field
from typing import Dict, List, Optional, Tuple

from . import ast as A

COLOUR = "colour"
SCALAR = "scalar"

# The decode words a leaf may state, and the `how` labels of a decision.
DECODES = ("srgb", "linear")
STATED, INFERRED, DEFAULTED = "stated", "inferred", "defaulted"

# `material` channels by use kind.
COLOUR_CHANS = ("base_colour", "emission")
SCALAR_CHANS = ("metallic", "roughness", "normal")

# A binding that is not a `let` (a parameter, a part name, a fn): the walk
# cannot see through it, so a `Name` bound to it records no use.
_OPAQUE = object()


@dataclass
class Leaf:
    """The elaborated decode of one `texture(image: …)` call."""
    line: int
    col: int
    decode: str
    how: str


@dataclass
class Elab:
    """The elaboration of one file: its leaves and its diagnostics."""
    leaves: Dict[Tuple[int, int], Leaf] = field(default_factory=dict)
    diagnostics: List[Tuple[str, str, A.Node]] = field(default_factory=list)
    # the resolver of this file's top-level `let` names, for an importer
    _file_scope: Optional["_Scope"] = None
    _walk: Optional["_Walk"] = None
    path: str = ""

    def export_leaf(self, name: str) -> Optional[Leaf]:
        """The leaf that the top-level `let name` of this file denotes, if any."""
        if self._walk is None or self._file_scope is None:
            return None
        ent = self._file_scope.names.get(name)
        if ent is None or ent is _OPAQUE:
            return None
        hit = self._walk.resolve(ent, self._file_scope, set())
        if hit is None:
            return None
        elab, key = hit
        return elab.leaves.get(key)


class _Scope:
    """A lexical scope: {name: bound expression | _OPAQUE} and its parent."""

    def __init__(self, names: Dict[str, object], parent: Optional["_Scope"]):
        self.names = names
        self.parent = parent

    def find(self, name: str):
        """(binding, owning scope) of `name`, or (None, None)."""
        sc = self
        while sc is not None:
            if name in sc.names:
                return sc.names[name], sc
            sc = sc.parent
        return None, None


def _scope_of(stmts, parent: Optional[_Scope]) -> _Scope:
    names: Dict[str, object] = {}
    for st in stmts:
        if isinstance(st, A.LetStmt):
            names[st.name] = st.expr
        elif isinstance(st, (A.FnStmt, A.ParamStmt, A.PartStmt, A.AnchorStmt,
                             A.SurfaceStmt, A.JointStmt, A.ShapeDef)):
            names[st.name] = _OPAQUE
    return _Scope(names, parent)


def _is_image_leaf(e) -> bool:
    return isinstance(e, A.Call) and e.head == "texture" and "image" in e.named


def _is_tex_op(e) -> bool:
    """A node that composes textures: a `mix`, `smoothstep`, `clamp` or `remap`
    call, a pattern with a `phase:`, or an infix `*`, `+` or `-` (plan step 2). An Ease `remap` is also
    followed; it holds no image leaf, so it records nothing."""
    if isinstance(e, A.Call):
        return (e.head in ("mix", "smoothstep", "clamp", "remap")
                or e.head in ("texture", "pattern") and "phase" in e.named)
    return isinstance(e, A.Bin) and e.op in ("*", "+", "-")


def _stated(call: A.Call) -> Optional[str]:
    d = call.named.get("decode")
    if isinstance(d, A.Name) and d.id in DECODES:
        return d.id
    return None


class _Walk:
    def __init__(self, imports: Dict[str, Elab], elab: Elab):
        self.imports = imports
        self.elab = elab
        self.calls: Dict[Tuple[int, int], A.Call] = {}
        # leaf key -> [(kind, line, col)] in walk order
        self.uses: Dict[Tuple[int, int], List[Tuple[str, int, int]]] = {}
        # cross-file SCALAR uses: (imported elab, leaf key, alias, member, use node)
        self.imported_scalar: List[Tuple[Elab, Tuple[int, int], str, str, A.Node]] = []

    # ---- resolution -------------------------------------------------------
    def resolve(self, e, scope: _Scope, seen: set):
        """(Elab, leaf key) of the image leaf that `e` denotes, or None."""
        if _is_image_leaf(e):
            return (self.elab, (e.line, e.col))
        if isinstance(e, A.Name):
            ent, owner = scope.find(e.id)
            if ent is None or ent is _OPAQUE or id(ent) in seen:
                return None
            seen.add(id(ent))
            return self.resolve(ent, owner, seen)
        if isinstance(e, A.FieldAcc) and isinstance(e.base, A.Name):
            alias = e.base.id
            ent, _ = scope.find(alias)
            if ent is None and alias in self.imports:
                other = self.imports[alias]
                if other._walk is None or other._file_scope is None:
                    return None
                sub = other._file_scope.names.get(e.name)
                if sub is None or sub is _OPAQUE:
                    return None
                return other._walk.resolve(sub, other._file_scope, set())
        return None

    # ---- use sites --------------------------------------------------------
    def visit(self, e, kind: str, scope: _Scope, seen: Optional[set] = None):
        """Record that `e` is read as `kind`. A `mix(a, b, mask: m)` visits `a`
        and `b` with `kind` and `m` with SCALAR."""
        seen = set(seen or ())      # a copy: siblings of a mix do not share it
        # follow a `let` alias chain to a `mix` call
        cur, cur_scope = e, scope
        while isinstance(cur, A.Name):
            ent, owner = cur_scope.find(cur.id)
            if ent is None or ent is _OPAQUE or id(ent) in seen:
                break
            seen.add(id(ent))
            cur, cur_scope = ent, owner
        if _is_tex_op(cur):
            self.visit_op(cur, kind, cur_scope, seen)
            return
        hit = self.resolve(e, scope, set())
        if hit is None:
            return
        elab, key = hit
        if elab is self.elab:
            self.uses.setdefault(key, []).append((kind, e.line, e.col))
        elif kind == SCALAR:
            alias = e.base.id if isinstance(e, A.FieldAcc) else ""
            name = e.name if isinstance(e, A.FieldAcc) else ""
            self.imported_scalar.append((elab, key, alias, name, e))

    def visit_op(self, op, kind: str, scope: _Scope, seen: set):
        """The operands of a texture operation (`_is_tex_op`), each with its use."""
        if isinstance(op, A.Bin):
            self.visit(op.left, kind, scope, seen)
            self.visit(op.right, kind, scope, seen)
            return
        if op.head in ("texture", "pattern"):
            self.visit(op.named["phase"], SCALAR, scope, seen)
            return
        if op.head == "mix":
            for a in op.pos[:2]:
                self.visit(a, kind, scope, seen)
            m = op.named.get("mask")
            if m is not None:
                self.visit(m, SCALAR, scope, seen)
            return
        if op.pos:
            self.visit(op.pos[0], kind if op.head == "remap" else SCALAR, scope, seen)

    def with_value(self, v, scope: _Scope):
        """A `finish … with:` / relief `with:` value: a Texture is a COLOUR use;
        a list holds one use per entry."""
        if isinstance(v, A.ListLit):
            for item in v.items:
                self.visit(item, COLOUR, scope)
        elif v is not None:
            self.visit(v, COLOUR, scope)

    # ---- the walk ---------------------------------------------------------
    def node(self, n, scope: _Scope):
        if isinstance(n, A.Call):
            if _is_image_leaf(n):
                self.calls[(n.line, n.col)] = n
            elif n.head == "material":
                for k, v in n.named.items():
                    if k in COLOUR_CHANS:
                        self.visit(v, COLOUR, scope)
                    elif k in SCALAR_CHANS:
                        self.visit(v, SCALAR, scope)
                    elif k == "inside":
                        self.with_value(v, scope)
            # an operation is reached through `visit` from the channel that reads it.
        elif isinstance(n, A.FinishStmt):
            self.with_value(n.material, scope)
            self.with_value(n.inside, scope)
        elif isinstance(n, A.ReliefStmt):
            self.with_value(n.material, scope)
        # children, with the scope each one sees
        if isinstance(n, A.ShapeDef):
            inner = _scope_of(n.body, scope)
            for st in n.body:
                self.node(st, inner)
            return
        if isinstance(n, A.Block):
            inner = _scope_of(n.stmts, scope)
            for st in n.stmts:
                self.node(st, inner)
            self.node(n.result, inner)
            return
        if isinstance(n, A.FnStmt):
            inner = _Scope({p[0]: _OPAQUE for p in n.params}, scope)
            for e in n.defaults.values():
                self.node(e, inner)
            self.node(n.body, inner)
            return
        if isinstance(n, A.Closure):
            inner = _Scope({p[0]: _OPAQUE for p in n.params}, scope)
            self.node(n.body, inner)
            return
        for fname in getattr(n, "__dataclass_fields__", {}):
            v = getattr(n, fname)
            if isinstance(v, A.Node):
                self.node(v, scope)
            elif isinstance(v, list):
                for x in v:
                    if isinstance(x, A.Node):
                        self.node(x, scope)
            elif isinstance(v, dict):
                for x in v.values():
                    if isinstance(x, A.Node):
                        self.node(x, scope)


def _line(uses, kind) -> int:
    return min((u[1], u[2]) for u in uses if u[0] == kind)[0]


def elaborate(stmts, imports: Optional[Dict[str, Elab]] = None, path: str = "") -> Elab:
    """The elaboration of one file. `stmts` is the file's top-level statements;
    `imports` maps each import alias to the elaboration of the imported module."""
    imports = imports or {}
    elab = Elab(path=path)
    walk = _Walk(imports, elab)
    file_scope = _scope_of(stmts, None)
    elab._file_scope = file_scope
    elab._walk = walk
    for st in stmts:
        walk.node(st, file_scope)
    for key, call in walk.calls.items():
        uses = walk.uses.get(key, [])
        stated = _stated(call)
        kinds = {u[0] for u in uses}
        if stated is not None:
            elab.leaves[key] = Leaf(call.line, call.col, stated, STATED)
        elif kinds == {COLOUR, SCALAR}:
            elab.leaves[key] = Leaf(call.line, call.col, "srgb", INFERRED)
            elab.diagnostics.append((
                "E-DECODE",
                f"this image is read as a colour at line {_line(uses, COLOUR)} and as a "
                f"scalar at line {_line(uses, SCALAR)}, so its decode is ambiguous — "
                f"state `decode: srgb` or `decode: linear` on the image",
                call))
        elif kinds == {COLOUR}:
            elab.leaves[key] = Leaf(call.line, call.col, "srgb", INFERRED)
        elif kinds == {SCALAR}:
            elab.leaves[key] = Leaf(call.line, call.col, "linear", INFERRED)
        else:
            elab.leaves[key] = Leaf(call.line, call.col, "srgb", DEFAULTED)
    for other, key, alias, name, node in walk.imported_scalar:
        leaf = other.leaves.get(key)
        if leaf is not None and leaf.how == DEFAULTED:
            lib = os.path.basename(other.path) or alias
            elab.diagnostics.append((
                "E-DECODE",
                f"`{alias}.{name}` is read as a scalar here, but its image in {lib} "
                f"states no decode and is used nowhere in {lib}, so it defaults to "
                f"srgb — state `decode: linear` on the image in {lib}",
                node))
    return elab


def of_module(mod) -> Elab:
    """The elaboration of a `modules.Module`, built once and kept on the module
    (the module cache already shares one `Module` per path)."""
    got = getattr(mod, "_texdecode", None)
    if got is not None:
        return got
    sub = {alias: of_module(m) for alias, m in mod.imports.items()}
    got = elaborate(mod.nodes, sub, path=mod.path)
    mod._texdecode = got
    return got
