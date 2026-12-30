"""Lints on symmetry that is written by hand (the symmetry plan, slice 0).

`I-CYCLE`: the body of a layout reads its copy index only through `mod(i, k)`, so the copies
repeat after `k`. A list says that with no index: `of [a, b]`.

`W-PHASE-SEAM`: copies on a closed ring, or the two sides of a `mirror`, take a phase that does
not come back to where it began. The motion then has a jump between the last copy and the first.

`W-ALTERNATE`: a list goes round a closed layout and does not come out even, so the pattern
breaks where the last copy meets the first.

`rust/aitna-core/src/symmetry.rs` is the twin. The two agree step for step: a change here is a
change there.
"""
import math

from . import ast as A
from . import refgraph

TAU = 2 * math.pi
# Layouts that take a list in `of`, and cycle through it copy by copy.
CYCLE_HEADS = ("linear", "ring", "radial", "grid", "place")
MAX_CYCLE = 6                     # a longer list is not shorter than the index
DEPTH = 32


def binder_of(call):
    """`(i, body)` of `head(…) of { i -> body }`, or None. A binder of the sort `Frame` is
    the frame of the copy and not its index."""
    c = call.blocks.get("of")
    if not isinstance(c, A.Closure) or not c.params:
        return None
    name, sort = c.params[0]
    return None if sort == "Frame" else (name, c.body)


def rebinds(node, name):
    """True when something inside `node` gives `name` a second meaning."""
    if isinstance(node, A.Closure) and any(p[0] == name for p in node.params):
        return True
    if isinstance(node, (A.LetStmt, A.FnStmt)) and node.name == name:
        return True
    if isinstance(node, A.FnStmt) and any(p[0] == name for p in node.params):
        return True
    return any(rebinds(c, name) for c in refgraph.child_nodes(node))


def cycle_length(body, name):
    """`k` when each use of the index `name` in `body` is inside `mod(name, k)` with one
    literal `k`, so the body has the period `k`. Else None."""
    if rebinds(body, name):
        return None
    ks = set()

    def walk(n):
        if isinstance(n, A.Call) and n.head == "mod" and len(n.pos) == 2 and not n.named \
                and isinstance(n.pos[0], A.Name) and n.pos[0].id == name \
                and isinstance(n.pos[1], A.Num):
            ks.add(n.pos[1].val)
            return True
        if isinstance(n, A.Name):
            return n.id != name
        return all([walk(c) for c in refgraph.child_nodes(n)])

    if not walk(body) or len(ks) != 1:
        return None
    k = ks.pop()
    return int(k) if k == int(k) and 2 <= k <= MAX_CYCLE else None


def cycle_message(head, name, k):
    return (f"copy `{name}` of this `{head}` depends on `mod({name}, {k})` only, so the copies "
            f"repeat after {k}. A list says it with no index: `{head}(…) of "
            f"[{', '.join('abcdef'[:k])}]`, where each entry is the body for one value of "
            f"`mod({name}, {k})`. (--no-improve to silence.)")


def loop_drivers(body):
    """The `angle` params that this shape drives with `animate … loop`."""
    angle = {s.name for s in body if isinstance(s, A.ParamStmt) and s.kind == "angle"}
    return {s.name for s in body
            if isinstance(s, A.AnimateStmt) and s.mode == "loop"} & angle


class Values:
    """Numbers at the defaults of the params. `lookup(name)` gives the expression that a
    name stands for, or None."""

    def __init__(self, lookup):
        self.lookup = lookup

    def ev(self, n, env, depth=0):
        if n is None or depth > DEPTH:
            return None
        if isinstance(n, A.Num):
            return n.val
        if isinstance(n, A.Name):
            if n.id in env:
                v = env[n.id]
                return v if isinstance(v, float) else self.ev(v, env, depth + 1)
            if n.id in ("pi", "tau"):
                return math.pi if n.id == "pi" else TAU
            return self.ev(self.lookup(n.id), {}, depth + 1)
        if isinstance(n, A.Unary):
            x = self.ev(n.operand, env, depth + 1)
            f = {"neg": 1.0, "°": math.pi / 180, "◌": TAU}.get(n.op)
            return None if x is None or f is None else (-x if n.op == "neg" else x * f)
        if isinstance(n, A.Bin):
            a, b = self.ev(n.left, env, depth + 1), self.ev(n.right, env, depth + 1)
            if a is None or b is None or (n.op == "/" and b == 0):
                return None
            return {"+": lambda: a + b, "-": lambda: a - b, "*": lambda: a * b,
                    "/": lambda: a / b}.get(n.op, lambda: None)()
        if isinstance(n, A.Call) and not n.named and not n.blocks and not n.clause_expr:
            xs = [self.ev(p, env, depth + 1) for p in n.pos]
            if None in xs:
                return None
            if n.head == "mod" and len(xs) == 2 and xs[1] != 0:
                return xs[0] - xs[1] * math.floor(xs[0] / xs[1])
            if n.head == "floor" and len(xs) == 1:
                return float(math.floor(xs[0]))
            if n.head == "deg" and len(xs) == 1:
                return xs[0] * math.pi / 180
        return None


def reads(node, names, lets, depth=0):
    """True when `node` reads one of `names`, also through the `let`s of the body."""
    if depth > DEPTH:
        return False
    if isinstance(node, A.Name):
        if node.id in names:
            return True
        e = lets.get(node.id)
        return e is not None and reads(e, names, lets, depth + 1)
    return any(reads(c, names, lets, depth + 1) for c in refgraph.child_nodes(node))


def phase_steps(body, name, drivers, lets):
    """Each expression that a layout adds to a driver, or subtracts from it, for the copy
    `name`: the `i * step` of `gait + i * step`."""
    out = []

    def walk(n):
        if isinstance(n, A.Bin) and n.op in ("+", "-"):
            for a, b in ((n.left, n.right), (n.right, n.left)):
                if reads(a, drivers, lets) and not reads(a, {name}, lets) \
                        and reads(b, {name}, lets) and not reads(b, drivers, lets):
                    out.append(b)
        for c in refgraph.child_nodes(n):
            walk(c)
    walk(body)
    return out


def body_lets(body):
    return {s.name: s.expr for s in body.stmts if isinstance(s, A.LetStmt)} \
        if isinstance(body, A.Block) else {}


def ring_count(call):
    """The expression of the number of copies when the layout closes on itself: a `ring` or
    a `radial`, also as the frames of a `place`. The number 2 for a `mirror`. Else None."""
    if call.head == "mirror":
        return 2.0
    if call.head == "place" and call.pos:
        c = call.pos[0]
        while isinstance(c, A.Pipe):
            c = c.left
        return ring_count(c) if isinstance(c, A.Call) and c.head in ("ring", "radial") else None
    if call.head in ("ring", "radial"):
        return call.named.get("count") or (call.pos[0] if call.pos else None)
    return None


def same(a, b):
    """True when two expressions have one text, apart from spaces."""
    if type(a) is not type(b):
        return False
    if isinstance(a, A.Num):
        return a.val == b.val
    if isinstance(a, A.Name):
        return a.id == b.id
    if isinstance(a, (A.Unary, A.Bin)) and a.op != b.op:
        return False
    if not isinstance(a, (A.Unary, A.Bin, A.VecLit)):
        return False
    x, y = list(refgraph.child_nodes(a)), list(refgraph.child_nodes(b))
    return len(x) == len(y) and all(same(p, q) for p, q in zip(x, y))


def closed_path(node, lookup, depth=0):
    """True when the text shows that a path closes: a `circle` or a `rect`, or a `catmull` or
    a `polyline` whose list ends at its first point."""
    while isinstance(node, A.Pipe):
        node = node.left
    if depth > DEPTH:
        return False
    if isinstance(node, A.Name):
        e = lookup(node.id)
        return e is not None and closed_path(e, lookup, depth + 1)
    if not isinstance(node, A.Call):
        return False
    if node.head in ("circle", "rect"):
        return True
    pts = node.pos[0] if node.head in ("catmull", "polyline") and node.pos else None
    return isinstance(pts, A.ListLit) and len(pts.items) > 2 and same(pts.items[0], pts.items[-1])


def list_break(call, values):
    """`(copies, entries)` when a list goes round a closed layout and does not come out even."""
    items = call.clause_expr.get("of")
    if not isinstance(items, A.ListLit) or len(items.items) < 2 or call.head == "mirror":
        return None
    n = ring_count(call)
    if call.head == "linear" and "offset" not in call.named and len(call.pos) < 2 \
            and closed_path(call.clause_expr.get("along"), values.lookup):
        n = call.named.get("count") or (call.pos[0] if call.pos else None)
    count = None if n is None else values.ev(n, {})
    k = len(items.items)
    if count is None or count != math.floor(count) or count <= k or count % k == 0:
        return None
    return int(count), k


def break_message(head, count, k):
    return (f"{count} copies go round this `{head}`, and the list has {k} entries, so the pattern "
            f"breaks where the last copy meets the first. Use a count that is a multiple of {k}, "
            f"such as {count // k * k} or {(count // k + 1) * k}")


def seam_turns(call, drivers, values):
    """The turns that a phase takes on the way round, when they are not a whole number."""
    b, n = binder_of(call), ring_count(call)
    if b is None or n is None or not drivers or rebinds(b[1], b[0]) \
            or any(rebinds(b[1], d) for d in drivers):
        return None
    name, body = b
    count = n if isinstance(n, float) else values.ev(n, {})
    if count is None or count < 2:
        return None
    lets = body_lets(body)
    for step in phase_steps(body, name, drivers, lets):
        a, z = (values.ev(step, {**lets, name: at}) for at in (0.0, count))
        if a is None or z is None:
            continue
        turns = (z - a) / TAU
        if abs(turns - math.floor(turns + 0.5)) > 1e-6:
            return turns
    return None


def seam_message(head, turns):
    if head == "mirror":
        return (f"the two sides of this `mirror` are {abs(turns) / 2:.3g} of a turn apart in "
                f"phase. A mirrored pair moves together or in turn, so the step is 0 or a half "
                f"turn: `{{ i: index -> …(phase: gait + i * 0.5◌) }}`")
    return (f"the phase goes {abs(turns):.3g} turns round this `{head}`, and that is not a whole "
            f"number. The motion has a jump between the last copy and the first. Give the step "
            f"as a whole number of waves over the count: `i * waves * tau / count`")
