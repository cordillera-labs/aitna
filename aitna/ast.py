"""Aitna AST nodes."""
from __future__ import annotations
from dataclasses import dataclass, field
from typing import List, Optional, Dict, Tuple, Any


@dataclass
class Node:
    line: int = 0
    col: int = 0
    # keyword-only so subclass positional signatures stay (line, col, <fields…>)
    end_line: int = field(default=0, kw_only=True)
    end_col: int = field(default=0, kw_only=True)


# ---- expressions ----
@dataclass
class Num(Node):
    val: float = 0.0
    ratio: bool = False   # a `%` literal — `20%` holds val 0.2 and sorts as Ratio
    # the literal's source TEXT (`12.5`, `20%`), kept so the exact value layer
    # reads the author's decimal, not the f64 (`W-ZFIGHT` Part 2). None on a
    # synthesized node: its exact value is then the f64 `val` itself.
    text: Optional[str] = field(default=None, compare=False, repr=False)


@dataclass
class Name(Node):
    id: str = ""


@dataclass
class Str(Node):              # "…" string literal (texture image paths)
    val: str = ""


@dataclass
class VecLit(Node):           # (a, b, c)  — fixed-arity tuple/vector
    items: List[Node] = field(default_factory=list)


@dataclass
class ListLit(Node):          # [a, b, c]
    items: List[Node] = field(default_factory=list)


@dataclass
class ChoiceSet(Node):        # <a, b, c>
    items: List[Node] = field(default_factory=list)


@dataclass
class Range(Node):            # a .. b
    lo: Node = None
    hi: Node = None


@dataclass
class Call(Node):
    head: str = ""
    pos: List[Node] = field(default_factory=list)
    named: Dict[str, Node] = field(default_factory=dict)
    blocks: Dict[str, "Closure"] = field(default_factory=dict)  # of/with
    clause_expr: Dict[str, Node] = field(default_factory=dict)   # along, with-expr


@dataclass
class Pipe(Node):
    left: Node = None
    right: Node = None        # a Call/Name (the transform)


@dataclass
class Bin(Node):
    op: str = ""
    left: Node = None
    right: Node = None


@dataclass
class Unary(Node):
    op: str = ""              # ∂ / boundary / neg / √ / the postfix units ° ◌
    operand: Node = None


@dataclass
class At(Node):
    base: Node = None
    coord: Node = None


@dataclass
class Subscript(Node):
    base: Node = None
    index: Node = None


@dataclass
class FieldAcc(Node):
    base: Node = None
    name: str = ""


@dataclass
class Closure(Node):
    params: List[Tuple[str, Optional[str]]] = field(default_factory=list)  # (name, sort?)
    body: Node = None


@dataclass
class Block(Node):                 # { let/fn locals … ; result-expr }
    stmts: List[Node] = field(default_factory=list)   # LetStmt / FnStmt only
    result: Node = None


@dataclass
class EmptyLit(Node):
    sort: Optional[str] = None


# ---- statements ----
@dataclass
class ImportStmt(Node):
    path: str = ""
    alias: str = ""


@dataclass
class LetStmt(Node):
    name: str = ""
    ann: Optional[str] = None
    expr: Node = None


@dataclass
class FnStmt(Node):
    name: str = ""
    params: List[Tuple[str, str]] = field(default_factory=list)
    ret: Optional[str] = None
    body: Node = None
    defaults: Dict[str, Node] = field(default_factory=dict)   # param -> its default value


@dataclass
class ParamStmt(Node):
    name: str = ""
    kind: str = ""
    domain: Node = None       # ChoiceSet | Range
    default: Node = None


@dataclass
class WhereStmt(Node):
    expr: Node = None


@dataclass
class AnimateStmt(Node):           # animate <name> [over] [<range>] [loop|pingpong|once]
    name: str = ""                 #   [period:_ | rate:_] [ease:_]
    domain: Node = None            # Range | None (defaults to the channel's domain)
    mode: str = ""                 # loop / pingpong / once / "" (renderer default)
    period: Node = None            # seconds per cycle (timebase) — excl. with rate
    rate: Node = None              # cycles per second — excl. with period
    ease: Node = None              # Ease value shaping normalized progress (§9)
    clip: str = ""                 # the `clip NAME = { … }` that holds the line; "" outside
    clip_at: Optional[Tuple[int, int]] = None   # the line and column of that `clip`


@dataclass
class SequenceStmt(Node):          # sequence NAME = [clip, { animate … }, …]
    name: str = ""
    # The name of the clip of each step. The lines of a step with no name stand in the body
    # before this statement, and their clip is `vocab.step_name(k, name)`.
    steps: List[str] = field(default_factory=list)
    steps_at: List[Tuple[int, int]] = field(default_factory=list)   # the line and column of each step


@dataclass
class RangesetAxis(Node):              # one entry of a `rangeset`: NAME | NAME over lo..hi | NAME = value
    name: str = ""                 # a joint, a param or a DOF, as in `animate`
    over: Node = None              # the range; None takes the full one
    value: Node = None             # the axis is held here


@dataclass
class RangesetStmt(Node):             # rangeset NAME = [axis, …]
    name: str = ""
    axes: List[RangesetAxis] = field(default_factory=list)


@dataclass
class LoadoutEntry(Node):          # one entry of a `loadout`: NAME = value
    name: str = ""                 # a param
    over: Node = None              # `NAME over lo..hi` has the form of a `rangeset`, and it is an error here
    value: Node = None


@dataclass
class LoadoutStmt(Node):           # loadout NAME = [param = value, …]
    name: str = ""
    entries: List[LoadoutEntry] = field(default_factory=list)


@dataclass
class PartStmt(Node):
    name: str = ""
    expr: Node = None


@dataclass
class AnchorStmt(Node):
    name: str = ""
    expr: Node = None


@dataclass
class SurfaceStmt(Node):
    name: str = ""
    expr: Node = None


@dataclass
class JointStmt(Node):
    name: str = ""
    jkind: str = ""           # hinge / slide
    of: Node = None           # the target part (`<kind> <part> to:…`); the `of` keyword is retired
    on: Node = None           # explicit parent joint it rides (`on <joint>`); nests the rig
    to: Node = None
    by: Optional[Node] = None  # joint-as-mount: the SUBJECT's port — seats like attach, plus the DOF
    reversed: bool = False     # negate the DOF sense (default = RH about the port's outward normal)
    dof_name: str = ""
    dof_kind: str = ""
    dof_domain: Node = None
    dof_default: Node = None
    dof_expr: Node = None        # derived (coupled) DOF: `-> name = expr` instead of a param
    # the formula read a pick, so the option in it is one of several values. `picks.py` sets it
    # on a joint; it is no field, because no source writes it
    picked = False


@dataclass
class AttachStmt(Node):
    shape: Node = None
    to: Node = None
    by: Optional[Node] = None
    at: Optional[Node] = None
    roll: Optional[Node] = None
    flip: bool = False


@dataclass
class FinishStmt(Node):             # finish <region> with:<material> [inside:<material>] [uv:box|triplanar|generated]
    target: Node = None            # part name / .front/.back / region selector (Solid|Surface)
    material: Node = None          # an expr of sort Material
    uv: str = ""                   # texture projection hint ("" = backend default)
    inside: Node = None            # the Material that fills the part; `with:` then covers it


@dataclass
class BreakStmt(Node):              # break <part | [parts] | all> with:fracture(…)
    target: Node = None            # the parts that break with one set of cracks
    fracture: Node = None          # a `fracture(…)` call with no solid in it


@dataclass
class ReliefStmt(Node):             # emboss <mark> depth:<d> [with:<m>] / engrave …
    kind: str = ""                 # "emboss" (raise, ∪) | "engrave" (recess, ∖)
    target: Node = None            # a NAMED charted mark (`surface m = disc r on face @ …`)
    depth: Node = None             # relief height/recess depth along the host normal
    material: Node = None          # optional finish of the relief's faces (sugar)


@dataclass
class EmitStmt(Node):
    items: List[Node] = field(default_factory=list)
    expr: Optional[Node] = None  # emit (fused expr)


@dataclass
class ShapeDef(Node):
    name: str = ""
    body: List[Node] = field(default_factory=list)


@dataclass
class ExprStmt(Node):
    expr: Node = None


def own_loop_name(body, st) -> str:
    """The name in the own loop of the `spin` `st`: its DOF, as the author wrote it. The
    joint, where `animate <dof>` does not drive this joint: a param or another joint has
    that name, or another joint has a DOF of that name (`evaluator.animated_joint`)."""
    taken = any(isinstance(s, (ParamStmt, JointStmt)) and s.name == st.dof_name
                or isinstance(s, JointStmt) and s.name != st.name
                and s.dof_name == st.dof_name for s in body)
    return st.name if taken else st.dof_name
