"""What the random programs must use, and what one program uses.

A word of the language that no generated program holds is a word that the generative lane does
not test. The list comes from the code that reads the language, so nobody has to remember it:

  * the words that the parser compares a token with (`clip`, `result`, `reversed`, `rest:`);
  * each head of `vocab.SIGNATURES`, with each of its options and clauses (`linear(up:)`);
  * each word that an argument takes (`scatter(dist: voronoi)`, `finish … uv: chart`);
  * each function, constant, unit, kind of a param, kind of a joint and easing;
  * the rows of `SYNTAX`, for a form that has no word of its own. That list is by hand.

`fuzz.coverage` is red for an item that no legal program uses, unless `EXCLUDED` gives the
reason. An entry of `EXCLUDED` that a program does use, or that no longer exists, is red too.
"""
from __future__ import annotations

import ast
import os
import re
from dataclasses import fields, is_dataclass

from . import ast as A
from . import easing, vocab
from .checker import DISTRIBUTIVE_UNARY, TEXTURE_DECODES, TEXTURE_FILTERS, TEXTURE_PATTERNS, UV_MODES
from .lexer_postfreeze import lex
from .parser_postfreeze import parse

# The text constants of the parser that are no words of the language: fields of the AST, names
# of its own functions, and words that a program cannot write there.
NOT_WORDS = frozenset(("angle", "boundary", "brackets", "col", "depth", "empty", "end_col", "end_line", "fill",
                       "hull", "k", "line", "loop", "neg", "operators", "ratio", "tau", "travel", "x"))

EXCLUDED: dict[str, str] = {
    "superfrustum": "no kernel builds it (E-UNBUILT)",
    "skin": "retired, and both checkers refuse it",
    "breakable": "no statement: the parser names `break` for it",
    "bounds": "no kernel builds it, and the checkers accept it",
    "mirror(by:)": "both checkers refuse each value of it",
    "planar(facing:)": "a flat face has one side: the reference refuses the word, and Rust ignores it",
    "map … on": "both checkers refuse it: a `map` has no layout on a face",
    "place … on": "both checkers refuse it: its frames have their place already",
}

# A bare word that an argument takes. `vocab.WORD_ARGS` has the ones with one shared refusal.
_WORDS = {
    **vocab.WORD_ARGS,
    ("texture", "pattern"): TEXTURE_PATTERNS, ("texture", "decode"): TEXTURE_DECODES,
    ("texture", "filter"): TEXTURE_FILTERS, ("pattern", ""): TEXTURE_PATTERNS,
    ("cap", "at"): ("start", "end"), ("mirror", "axis"): ("x", "y", "z"),
    ("strut", ""): ("box", "cyl"),
}


# Forms with no word of their own: `name -> pattern of the text`.
SYNTAX = {
    "∪": "∪", "∩": "∩", "∖": "∖", "∂": "∂", "∅": "∅",
    "S @ (u, v)": r"@ \([\d.]+, [\d.]+\)", "S @ (a..b, c..d)": r"@ \([\d.]+\.\.[\d.]+, ",
    "path @ t": r"\) @ [\d.]+\)", "path @ a..b": r"\) @ [\d.]+\.\.[\d.]+\)",
    "edge @ a..b": r"(∂|edges).*\) @ [\d.]+\.\.[\d.]+", "@ center": "@ center", "@ axis": "@ axis",
    ".front": r"\.front\b", ".back": r"\.back\b", "loft([…])": r"loft\(\[", "hull([…])": r"hull\(\[",
    "selective bevel": r"bevel\(\(?(edges|\(*∂)", "selective round": r"round\(\(?(edges|\(*∂)",
    "of [cycle]": r"of \[", "binder: index": "index ->", "binder: Frame": "Frame ->",
    "binder with no sort": r"\{ \w+ ->", "binder: Surface": "Surface ->", "count in <…>": "count in <",
    "Solid in <…>": "Solid in <", "Material in <…>": "Material in <", "Vec3 in <…>": "Vec3 in <",
    "Shape in <…>": "Shape in <", "a pick by name": r"\(grip: bar", "port of an instance": r"by: ?foot",
    "a ratio": r"\d%", "finish [a, b]": r"\n  finish \[",
    "finish with: [m, n]": r"with: ?\[", "fn f(x: S = v)": r"fn \w+\(\w+: \w+ = ", "f, for f()": r"= slab ",
    "a joint of an instance": r"animate \w+\.\w+",
    "a block body": r"\{\n    let|\{\n  let", "a pipe in an ease": r"ease: \([^\n]*\|> ",
}


def parser_words() -> set[str]:
    """Each lower-case text constant of the parser, without the texts of its documentation."""
    path = os.path.join(os.path.dirname(os.path.abspath(__file__)), "parser_postfreeze.py")
    with open(path, encoding="utf-8") as fh:
        tree = ast.parse(fh.read())
    return {n.value for n in ast.walk(tree) if isinstance(n, ast.Constant) and isinstance(n.value, str)
            and re.fullmatch(r"[a-z][a-z_]*", n.value)}


def vocabulary() -> set[str]:
    """Each item that a program must use, `EXCLUDED` included."""
    out = parser_words() - NOT_WORDS
    out |= set(vocab.OPERATOR_HEADS) | set(vocab.PATH_HEADS) | set(vocab.SIGNATURES) | set(vocab.SCALAR_FNS)
    out |= set(vocab.CONSTS) | set(vocab.BOOLS) | set(vocab.UNIT_OPS) | set(DISTRIBUTIVE_UNARY)
    out |= set(vocab.JOINT_KINDS) | set(vocab.JOINT_KIND_SUGAR) | set(vocab.ANIM_MODES)
    out |= set(easing.FAMILIES) | {f".{v}" for v in easing.VARIANTS}
    out |= {f"param: {kind}" for kind in vocab.KIND_NAMES}
    out |= {f"uv: {mode}" for mode in UV_MODES}
    for head, sig in vocab.SIGNATURES.items():
        out |= {f"{head}({name}:)" for name in sig.options}
        out |= {f"{head} … {word}" for word in sig.clauses}
    for (head, slot), words in _WORDS.items():
        out |= {f"{head}({slot + ': ' if slot else ''}{word})" for word in words}
    return out | set(SYNTAX)


def _nodes(value):
    if isinstance(value, A.Node):
        yield value
    if is_dataclass(value):
        value = [getattr(value, f.name) for f in fields(value)]
    elif isinstance(value, dict):
        value = list(value.values())
    if isinstance(value, (list, tuple)):
        for v in value:
            yield from _nodes(v)


# The parser lowers these calls to operators, so the tree does not hold the word.
_LOWERED = vocab.BOOL_HEADS | {"boundary"}
_HEADS = (set(vocab.SIGNATURES) | set(vocab.OPERATOR_HEADS)) - _LOWERED
_DECLARES = {"part", "let", "param", "anchor", "surface", "joint", "fn", "as", "clip"}


def used(src: str) -> set[str]:
    """The items of [`vocabulary`] that the program `src` uses. A name that the program declares
    is no use of the word: `part bar` does not use a word `bar`."""
    out, before = {name for name, pattern in SYNTAX.items() if re.search(pattern, src)}, ""
    for t in lex(src):
        if t.kind in ("IDENT", "KEYARG", "SYM", "SORT") and before not in _DECLARES and t.val not in _HEADS:
            out.add(f".{t.val}" if before == "." else t.val)
        before = t.val
    for n in _nodes(parse(src)):
        if isinstance(n, A.ParamStmt):
            out.add(f"param: {n.kind}")
        elif isinstance(n, A.FinishStmt) and n.uv:
            out.add(f"uv: {n.uv}")
        elif isinstance(n, A.Pipe) and isinstance(n.right, A.Name):
            out.add(n.right.id)                         # `s |> double_sided`
        elif isinstance(n, A.Call):
            out.add(n.head)
            out |= {f"{n.head}({name}:)" for name in n.named}
            out |= {f"{n.head} … {word}" for word in (*n.clause_expr, *n.blocks)}
            words = [("", v) for v in n.pos[:1]] + list(n.named.items())
            out |= {f"{n.head}({slot + ': ' if slot else ''}{v.id})" for slot, v in words if isinstance(v, A.Name)}
    return out


def audit(programs) -> tuple[set[str], list[str]]:
    """`(the items that the programs use, the faults)`."""
    want, seen = vocabulary(), set()
    for src in programs:
        seen |= used(src)
    faults = [f"no program uses `{w}`" for w in sorted(want - seen - set(EXCLUDED))]
    faults += [f"`EXCLUDED` has `{w}`, and a program uses it" for w in sorted(seen & set(EXCLUDED))]
    faults += [f"`EXCLUDED` has `{w}`, and the language does not" for w in sorted(set(EXCLUDED) - want)]
    return seen & want, faults
