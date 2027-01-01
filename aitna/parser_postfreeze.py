"""Aitna parser — POST-FREEZE (migration in progress, GRAMMAR_SPEC r7).

The pre-freeze `aitna.parser` / `aitna.lexer` stay live and untouched (the main
test suite + the grammar-freeze oracles keep running on the pre-freeze corpus)
until the atomic cutover. This sibling is the route-A hand-migration of that RD
parser to the frozen grammar: parenthesized-only calls, `#` comments,
significant NEWLINE (logical-line rule), `empty(Solid)`, whitespace-insensitive
`√` prefix. The pre↔post equivalence that BUILT the twins was construction
scaffolding, now spent — proven at the time by `migrate_check` (AST) and
`parser_swap_ir_equiv` (wire IR), both RETIRED (S3), along with the geometry
`vertex_oracle`. The committed twins are authoritative and guarded ongoing by
`ir_equiv` (twin↔Rust, byte-exact — the permanent keeper) and
`test_ir_wire_postfreeze` (each twin compiles byte-exact to its golden). At
cutover this file becomes `aitna/parser.py`.
"""
from __future__ import annotations
import dataclasses
import sys
from typing import List
from .lexer_postfreeze import Tok, lex
from . import ast as A
from . import level
from . import vocab


class ParseError(Exception):
    def __init__(self, msg, line, col):
        super().__init__(msg)
        self.msg, self.line, self.col = msg, line, col


CLAUSE_BLOCK = {"of"}             # `of { … }` = the body closure (the only block clause)
# `with` names an APPLIED RESOURCE, never a body: `connect … with strut` (bare expr here),
# `finish … with:<m>` (a KEYARG, handled separately). `from` = provenance selector head.
CLAUSE_EXPR = {"along", "from", "with"}
# words that begin a statement (stop expression/arg gathering)
STMT_KW = {"shape", "part", "anchor", "surface", "joint", "emit", "let", "fn",
           "import", "param", "where", "attach", "animate", "finish", "break",
           "emboss", "engrave"}
ANIM_MODES = vocab.ANIM_MODES              # single source (vocab) — shared with the checker
ANIM_KEYARGS = {"period", "rate", "ease"}   # colon args after the mode


def pipe_after_clause_msg(key: str) -> str:
    """The E-PARSE text for a `|>` right after a clause value (`ease: e |> f(…)`).
    A clause value is ONE postfix term, so the statement ends before the pipe;
    the message names the two spellings that parse. `parser.rs` (the
    `PipeAfterClause` error) holds the same text."""
    eg = (" — e.g. `ease: (back.out |> clamp(0, 1))` or `ease: clamp(back.out, 0, 1)`"
          if key == "ease" else "")
    return (f"unexpected '|>' after the `{key}:` value — a clause value is one term, and "
            f"the statement ends before the pipe. Put the pipe in parentheses, "
            f"`{key}: (v |> f(…))`, or write the call, `{key}: f(v, …)`{eg}.")


def dof_value_msg(value):
    """The text for `-> t: distance = 0.4` (AF-443). Rust twin: `parser.rs::dof_value`."""
    return (f"a DOF takes no `=`: write its value at rest as `rest: {value}`, and its range as "
            f"`in lo..hi`.")


def applied_value_msg(bracket: str) -> str:
    """The E-PARSE text for an argument list glued to a value (`(a/b)(1, 2)`)."""
    return (f"unexpected {bracket!r}: a value can't take an argument list — "
            f"arguments belong in the head's own parentheses, `head(a, b)`.")


def stray_clause_msg(word: str) -> str:
    """The E-PARSE text for a clause on a value that takes none (`1 of { … }`, AF-444)."""
    return (f"`{word}` belongs to a call or a name, and it follows another value: write the "
            f"clause in the parentheses with its call")


def unit_glue_msg(op: str, operand: str) -> str:
    """The E-PARSE text for a spaced unit operator (`0.25 ◌`)."""
    return (f"`{op}` must be glued to its operand — write `{operand}{op}`, with no space.")


def minus_glue_msg(t, after_result=False) -> str:
    """The E-PARSE text for a prefix `-` with a space before its operand (`- x`), which starts
    with the token `t`. After the word `result` of a block, the author can mean a subtraction."""
    shown = t.val if t.kind in ("NUM", "IDENT") else "(…)" if t.val == "(" else "x"
    text = f"a prefix `-` must be glued to its operand — write `-{shown}`, with no space."
    if after_result:
        text += (" The word `result` starts the value of a block. To subtract from a value with that "
                 "name, give it another name.")
    return text


def unit_operand_msg(op: str, name: str = "") -> str:
    """The E-PARSE text for a unit operator on an operand it does not take
    (`frac◌`, `f(x)°`, `45°°`)."""
    what = f"the name `{name}`" if name else "this operand"
    x = name or "x"
    return (f"`{op}` takes a number or a parenthesized expression, not {what} — write "
            f"`{vocab.UNIT_OPS[op]}({x})` or `({x}){op}`.")


def unit_no_operand_msg(op: str) -> str:
    """The E-PARSE text for a unit operator with nothing before it."""
    return (f"`{op}` has no operand — a unit operator follows its number or its "
            f"parenthesized expression, `0.25{op}` or `(1/7){op}`.")


# `parser.rs` (`ParseError::StrayUnit`) holds the same three unit texts.

# (No head registry: ANY Name head may take juxtaposed args — primitives,
#  combinators, and user fns alike. A head with no args collapses back to a bare
#  Name in parse_app. Greedy juxtaposition + keyword delimiters do the rest.)

BINOPS_OR = {"∪", "∖"}   # `•` is intentionally NOT an operator (reserved, e.g. for a
                          # future dot product); smooth-min is the prefix `smoothmin(a,b,k:)`
# The call form of an operator sign (GRAMMAR_SPEC §3.6): `union(a, b)` is `a ∪ b`, and
# `boundary(a)` is `∂ a`. The parser lowers it, so the pipeline only ever sees the sign.
SIGN_HEADS = {"union": "∪", "difference": "∖", "intersect": "∩", "boundary": "∂"}
CMP = {"<", ">", "<=", ">=", "==", "!="}


# How the AST holds `import std "surfaces"`: the path `std:surfaces` (GRAMMAR_SPEC §3).
STD = "std:"


def std_path_msg(path: str) -> str:
    """The text for `import "std:surfaces"`, the inner form of a library import."""
    return f'write `import std "{path[len(STD):]}"` for a module of the standard library'


def sign_forms(word: str) -> str:
    """The two forms of an operator, as each error text shows them."""
    return (f"write `{word}(a)` or `∂ a`" if word == "boundary"
            else f"write `{word}(a, b)` or `a {SIGN_HEADS[word]} b`")


def sign_word_msg(word: str) -> str:
    """The text for `a union b` and `boundary a`, which retired on 2026-12-29. `signcall.rs`
    holds the same texts as this function and the three below."""
    return f"`{word}` is a function — {sign_forms(word)}"


def sign_call_msg(word: str, got: int, named: str, one_list: bool) -> str:
    """The text for a call form that has no reading."""
    if named:
        blend = " (a smooth blend is `smoothmin(a, b, k: 0.01)`)" \
            if word == "union" and named == "k" else ""
        return f"`{word}` takes no argument `{named}:` — {sign_forms(word)}{blend}"
    if word == "boundary":
        return f"`boundary` takes ONE value, got {got} — {sign_forms(word)}"
    if one_list:
        return (f"`{word}` takes its values as arguments, not as one list — "
                f"write `{word}(a, b)`, not `{word}([a, b])`")
    return f"`{word}` takes two or more values, got {got} — {sign_forms(word)}"


def sign_clause_msg(word: str, clause: str) -> str:
    """The text for `union(a, b) on s`."""
    return f"`{word}(…)` takes no `{clause}` clause — it is the value of an operator, as `(a ∪ b)` is"


def sign_pipe_msg(word: str, op: str) -> str:
    """The text for `s |> difference(b) ∪ c`: the `∪` binds first, so the call has one value."""
    return (f"`{op}` binds before `|>`, so this `{word}(…)` does not get the value on the "
            f"left of the pipe — write `(s |> {word}(b)) {op} c`")


def _lower_sign_calls(node, bad: list):
    """Rewrite each `union(a, b, …)` below `node` to the tree of `a ∪ b ∪ …`, and each
    `boundary(a)` to the tree of `∂ a`.

    The call form has no meaning of its own, so no pass after the parser sees it. A pipe
    puts its left side first: `body |> difference(hole)` is `body ∖ hole`. Each node of
    the fold takes the span of the whole form, because a part of `union(a, b, c)` is not
    an expression. `bad` receives `(line, col, message)` for a form with no reading."""
    if isinstance(node, (list, tuple)):
        return type(node)(_lower_sign_calls(x, bad) for x in node)
    if isinstance(node, dict):
        return {k: _lower_sign_calls(v, bad) for k, v in node.items()}
    if not isinstance(node, A.Node):
        return node
    form, first = node, []
    if isinstance(node, A.Pipe):
        right, op = node.right, ""
        while isinstance(right, A.Bin):
            right, op = right.left, right.op
        if isinstance(right, A.Name) and right.id in SIGN_HEADS and not op:
            right = A.Call(right.line, right.col, head=right.id)        # `s |> boundary`
        if isinstance(right, A.Call) and right.head in SIGN_HEADS:
            if not op:
                form, first = right, [node.left]
            elif len(right.pos) == 1 and not right.named and right.head != "boundary":
                bad.append((right.line, right.col, sign_pipe_msg(right.head, op)))
                return node
    if isinstance(form, A.Call) and form.head in SIGN_HEADS:
        op = SIGN_HEADS[form.head]
        args = [_lower_sign_calls(x, bad) for x in first + form.pos]
        if form.named or (len(args) != 1 if op == "∂" else len(args) < 2):
            bad.append((form.line, form.col, sign_call_msg(
                form.head, len(args), next(iter(form.named), ""),
                isinstance(args[0], A.ListLit) if args else False)))
            return node
        span = {"line": node.line, "col": node.col,
                "end_line": node.end_line, "end_col": node.end_col}
        if op == "∂":
            return A.Unary(op=op, operand=args[0], **span)
        out = args[0]
        for x in args[1:]:
            out = A.Bin(op=op, left=out, right=x, **span)
        return out
    for f in dataclasses.fields(node):
        v = getattr(node, f.name)
        if isinstance(v, (A.Node, list, tuple, dict)):
            setattr(node, f.name, _lower_sign_calls(v, bad))
    return node


class Parser:
    def __init__(self, toks: List[Tok]):
        self.toks = toks
        self.i = 0
        self._block_depth = 0   # >0 while inside a {} block body → `result` is the
                                # result keyword there (and only there)
        self._in_coord = False  # while parsing the coordinate of an `@`
        self._no_juxt = 0       # >0 while parsing a RANGE-domain expr (`animate … over
                                # <dom>`): a bare Name head must NOT gather juxtaposed
                                # args, so a trailing mode word / keyarg (`over dom loop`,
                                # `over dom period: 2`) is left for the animate clause loop
                                # instead of being swallowed into a call (§3.6).

    # -- token helpers --
    def peek(self, k=0) -> Tok:
        j = min(self.i + k, len(self.toks) - 1)
        return self.toks[j]

    def at_sym(self, *vals) -> bool:
        t = self.peek()
        return t.kind == "SYM" and t.val in vals

    def at_word(self, *vals) -> bool:
        t = self.peek()
        return t.kind in ("IDENT", "SORT") and t.val in vals

    def next(self) -> Tok:
        t = self.toks[self.i]
        if self.i < len(self.toks) - 1:
            self.i += 1
        return t

    def _skip_newlines(self):
        while self.peek().kind == "NEWLINE":
            self.next()

    def _end_stmt(self):
        """POST-FREEZE: a statement ends at a significant NEWLINE (the logical-line
        rule) or a list terminator (`}` / EOF). Anything else is a leftover token —
        a run-on / cross-line-absorbed statement — so fail loud."""
        t = self.peek()
        if t.kind == "NEWLINE":
            self._skip_newlines()
        elif t.kind == "EOF" or (t.kind == "SYM" and t.val == "}"):
            pass
        else:
            self._reject_sign_line()
            raise ParseError(
                f"unexpected '{t.val or t.kind}' after a complete statement — one "
                f"statement per line; start a new statement on its own line.",
                t.line, t.col)

    def expect_sym(self, val) -> Tok:
        t = self.peek()
        if not (t.kind == "SYM" and t.val == val):
            raise ParseError(f"expected '{val}', got '{t.val or t.kind}'", t.line, t.col)
        return self.next()

    def expect_kind(self, kind) -> Tok:
        t = self.peek()
        if t.kind != kind:
            raise ParseError(f"expected {kind}, got '{t.val or t.kind}'", t.line, t.col)
        return self.next()

    def _tok_end(self, t: Tok):
        if t.kind == "EOF":
            return (t.line, t.col)
        if t.kind == "KEYARG":
            w = len(t.val) + 1
        elif t.kind == "STR":
            w = len(t.val) + 2
        else:
            w = len(t.val)
        return (t.line, t.col + w)

    def _finish(self, node: A.Node) -> A.Node:
        end = self.toks[max(0, self.i - 1)]
        node.end_line, node.end_col = self._tok_end(end)
        return node

    # name possibly written as KEYARG (name:) or IDENT then ':'
    def name_colon(self) -> str:
        t = self.peek()
        if t.kind == "KEYARG":
            self.next()
            return t.val
        if t.kind in ("IDENT", "SORT"):
            self.next()
            self.expect_sym(":")
            return t.val
        raise ParseError("expected name and ':'", t.line, t.col)

    # ===================== program =====================
    def parse_program(self) -> List[A.Node]:
        stmts = []
        self._skip_newlines()
        while self.peek().kind != "EOF":
            stmts.append(self.parse_toplevel())
            self._end_stmt()
        if any(t.kind == "IDENT" and t.val in SIGN_HEADS for t in self.toks):
            bad = []
            stmts = _lower_sign_calls(stmts, bad)
            if bad:
                line, col, msg = min(bad)
                raise ParseError(msg, line, col)
        return stmts

    def parse_toplevel(self) -> A.Node:
        t = self.peek()
        if self.at_word("import"):
            return self.parse_import()
        if self.at_word("fn"):
            return self.parse_fn()
        if self.at_word("let"):
            return self.parse_let()
        # name = shape { ... }   OR   name = expr  (compact)  OR bare expr
        if t.kind in ("IDENT",) and self.peek(1).kind == "SYM" and self.peek(1).val == "=":
            name = self.next().val
            self.expect_sym("=")
            if self.at_word("shape"):
                return self.parse_shape(name, t)
            expr = self.parse_expr()
            return A.LetStmt(t.line, t.col, name=name, ann=None, expr=expr)
        # No bare top-level expression. The frozen grammar's p_toplevel accepts
        # only import / fn / let / `NAME = shape {…}` / `NAME = expr` — a naked
        # expression is a parse REJECT (grammar_peg + the Rust port both reject
        # it; see oracle NEGATIVES 'bare top-level expr'). The pre-freeze source
        # parser still accepts it as an ExprStmt; this migrating parser does not.
        self._reject_sign_line()
        raise ParseError(
            f"unexpected '{t.val or t.kind}' at top level — a top-level "
            f"statement must be import / fn / let / a `name = …` binding",
            t.line, t.col)

    def parse_import(self) -> A.Node:
        t = self.next()  # import
        # the path is a quoted string literal: import "lib/parts" as p. The word `std`
        # before it names the standard library: import std "surfaces" as sf
        std = self.at_word("std")
        if std:
            self.next()
        pt = self.peek()
        if pt.kind != "STR":
            raise ParseError("import path must be a quoted string, "
                             'e.g. import "lib/parts" as p', pt.line, pt.col)
        path = self.next().val
        if std:
            path = STD + path
        elif path.startswith(STD):
            raise ParseError(std_path_msg(path), pt.line, pt.col)
        alias = ""
        if self.at_word("as"):
            self.next()
            alias = self.expect_kind("IDENT").val
        return self._finish(A.ImportStmt(t.line, t.col, path=path, alias=alias))

    def parse_shape(self, name, t) -> A.Node:
        self.next()  # shape
        self.expect_sym("{")
        body = []
        self._skip_newlines()
        while not self.at_sym("}"):
            if self.peek().kind == "EOF":
                raise ParseError("unterminated shape body", t.line, t.col)
            if self._at_clip():
                body += self.parse_clip()
            elif self.at_word("sequence") and self.peek(1).kind == "IDENT":
                body += self.parse_sequence()
            elif self.at_word("rangeset", "loadout") and self.peek(1).kind == "IDENT":
                body.append(self.parse_rangeset())
            elif self.at_word(*vocab.RANGESET_WORDS, *vocab.LOADOUT_WORDS) and self.peek(1).kind == "IDENT" \
                    and [self.peek(k).val for k in (2, 3)] == ["=", "["]:
                poses = self.at_word(*vocab.RANGESET_WORDS)
                raise ParseError(vocab.RANGESET_SYNTAX if poses else vocab.LOADOUT_SYNTAX, self.peek().line, self.peek().col)
            else:
                body.append(self.parse_shape_stmt())
            self._end_stmt()
        self.expect_sym("}")
        body = self._desugar_spins(body)
        return self._finish(A.ShapeDef(t.line, t.col, name=name, body=body))

    def _desugar_spins(self, body):
        """`spin` joints → `hinge` (downstream sees only hinge/slide).  A spin that
        nothing animates gets a default `animate <dof> loop` (`ast.own_loop_name`) — a
        bare spin spins on its own; declare your own `animate`/coupled driver to control it.  Coupled
        spins (`-> name = driver`) are NOT auto-looped (the driver controls them)."""
        animated = {s.name for s in body if isinstance(s, A.AnimateStmt)}
        extra = []
        for st in body:
            if isinstance(st, A.JointStmt) and st.jkind in vocab.JOINT_KIND_SUGAR:
                st.jkind = vocab.JOINT_KIND_SUGAR[st.jkind]
                if (st.dof_expr is None and st.dof_name
                        and st.dof_name not in animated and st.name not in animated):
                    extra.append(A.AnimateStmt(st.line, st.col,
                                               name=A.own_loop_name(body, st),
                                               mode="loop"))
        return body + extra

    # ===================== shape statements =====================
    def parse_shape_stmt(self) -> A.Node:
        t = self.peek()
        if self.at_word("param"):
            return self.parse_param()
        if self.at_word("where"):
            self.next()
            return self._finish(A.WhereStmt(t.line, t.col, expr=self.parse_expr()))
        if self.at_word("animate"):
            return self.parse_animate()
        if self.at_word("let"):
            return self.parse_let()
        if self.at_word("fn"):
            return self.parse_fn()
        if self.at_word("part"):
            self.next(); nm = self.expect_kind("IDENT").val; self.expect_sym("=")
            return self._finish(A.PartStmt(t.line, t.col, name=nm, expr=self.parse_expr()))
        if self.at_word("anchor"):
            self.next(); nm = self.expect_kind("IDENT").val; self.expect_sym("=")
            return self._finish(A.AnchorStmt(t.line, t.col, name=nm, expr=self.parse_expr()))
        if self.at_word("surface"):
            self.next(); nm = self.expect_kind("IDENT").val; self.expect_sym("=")
            return self._finish(A.SurfaceStmt(t.line, t.col, name=nm, expr=self.parse_expr()))
        if self.at_word("joint"):
            return self.parse_joint()
        if self.at_word("attach"):
            return self.parse_attach()
        if self.at_word("finish"):
            return self.parse_finish()
        if self.at_word("break"):
            return self.parse_break()
        if self.at_word("emboss", "engrave"):
            return self.parse_relief()
        if self.at_word("emit"):
            return self.parse_emit()
        # bare assignment detection: IDENT '=' ...  (this is an E-BIND error, but we
        # parse it so the checker can report it cleanly)
        if t.kind == "IDENT" and self.peek(1).kind == "SYM" and self.peek(1).val == "=":
            nm = self.next().val; self.expect_sym("=")
            return self._finish(A.ExprStmt(t.line, t.col, expr=A.Bin(t.line, t.col, op="bare=",
                              left=A.Name(t.line, t.col, id=nm), right=self.parse_expr())))
        self._reject_sign_line()
        if t.val == "breakable":
            raise ParseError(vocab.BREAK_SYNTAX, t.line, t.col)
        raise ParseError(f"unexpected '{t.val or t.kind}' in shape body", t.line, t.col)

    def _at_clip(self) -> bool:
        """`clip` is no reserved word: it starts a statement only before a name or a `{`."""
        return self.at_word("clip") and (self.peek(1).kind == "IDENT" or
                                         self.peek(1).kind == "SYM" and self.peek(1).val == "{")

    def parse_clip(self) -> List[A.Node]:
        """`clip NAME = { animate … }`: the `animate` lines, each with the name of the clip. The
        body of a shape stays flat, so each reader of its `animate` lines sees them."""
        t = self.next()  # clip
        bad = ParseError(vocab.CLIP_SYNTAX, t.line, t.col)
        if self.peek().kind != "IDENT":
            raise bad
        name = self.next().val
        if not self.at_sym("="):
            raise bad
        self.next()
        return self._clip_lines(name, t, bad)

    def parse_sequence(self) -> List[A.Node]:
        """`sequence NAME = [clip, { animate … }]`: the lines of the steps with no name, and the statement."""
        t = self.next()  # sequence
        bad = ParseError(vocab.SEQUENCE_SYNTAX, t.line, t.col)
        out, st = [], A.SequenceStmt(t.line, t.col, name=self.next().val)
        for sym in "=[":
            if not self.at_sym(sym):
                raise bad
            self.next()
        while not self.at_sym("]"):
            at = self.peek()
            if self.at_sym("{"):
                name = vocab.step_name(len(st.steps) + 1, st.name)
                out += self._clip_lines(name, at, bad)
            elif at.kind == "IDENT":
                name = self.next().val
            else:
                raise bad
            st.steps.append(name)
            st.steps_at.append((at.line, at.col))
            if self.at_sym(","):
                self.next()
            elif not self.at_sym("]"):
                raise bad
        self.next()
        if not st.steps:
            raise bad
        return [*out, self._finish(st)]

    def _clip_lines(self, name, t, bad) -> List[A.Node]:
        """`{ animate … }`: the lines of the clip `name`, which starts at the token `t`."""
        if not self.at_sym("{"):
            raise bad
        self.next()
        out = []
        self._skip_newlines()
        while not self.at_sym("}"):
            if not self.at_word("animate"):
                raise bad
            st = self.parse_animate()
            st.clip, st.clip_at = name, (t.line, t.col)
            out.append(st)
            self._end_stmt()
        self.expect_sym("}")
        if not out:
            raise bad
        return out

    def parse_axis_name(self) -> str:
        """`lift`, or `left.shoulder`: a joint of the shape in the part `left`."""
        name = self.expect_kind("IDENT").val
        while self.at_sym(".") and self.peek(1).kind == "IDENT":
            self.next()
            name += "." + self.next().val
        return name

    def parse_rangeset(self) -> A.Node:
        """`rangeset NAME = [axis, axis over lo..hi, axis = value]`, and `loadout NAME = [param = value]`, which
        has the same form. The checker refuses the other entries of a loadout."""
        t = self.next()  # rangeset | loadout
        loadout = t.val == "loadout"
        bad = ParseError(vocab.LOADOUT_SYNTAX if loadout else vocab.RANGESET_SYNTAX, t.line, t.col)
        st = (A.LoadoutStmt if loadout else A.RangesetStmt)(t.line, t.col, name=self.next().val)
        entries, entry = (st.entries, A.LoadoutEntry) if loadout else (st.axes, A.RangesetAxis)
        for sym in "=[":
            if not self.at_sym(sym):
                raise bad
            self.next()
        while not self.at_sym("]"):
            at = self.peek()
            if at.kind != "IDENT":
                raise bad
            axis = entry(at.line, at.col, name=self.parse_axis_name())
            if self.at_word("over"):
                self.next()
                axis.over = self.parse_range()
            elif self.at_sym("="):
                self.next()
                axis.value = self.parse_expr()
            entries.append(self._finish(axis))
            if self.at_sym(","):
                self.next()
            elif not self.at_sym("]"):
                raise bad
        self.next()
        if not entries:
            raise bad
        return self._finish(st)

    def kind_name(self) -> str:
        kt = self.peek()
        if kt.kind not in ("IDENT", "SORT"):
            raise ParseError(f"expected IDENT, got '{kt.val or kt.kind}'",
                             kt.line, kt.col)
        return vocab.kind_name(self.next().val)

    def parse_param(self) -> A.Node:
        t = self.next()  # param
        nm = self.name_colon()
        # `kind_name ::= IDENT | SORT` (GRAMMAR_SPEC.md:429) — sort names are
        # CASE-INSENSITIVE here, so `param r: Distance` is legal and reads the
        # same kind as `param r: distance`. This parser read `IDENT` alone until
        # 2026-08-17 and refused the capitalized spelling the spec blesses, while
        # the PEG and the Rust parser accepted it (AUTHORING_ISSUES AF-28). No
        # corpus asset writes the form, so `same_source_equiv` never saw it.
        kind = self.kind_name()
        # `in <domain>` is optional: an omitted domain means the full math domain
        # for the kind (brief §12 / cheatsheet) — e.g. a continuously-spinning
        # `param spin: angle = 0`. Membership/W-RANGE checks simply don't fire.
        domain = None
        if self.at_word("in"):
            self.next()  # in
            domain = self.parse_domain()
        default = None
        if self.at_sym("="):
            self.next()
            default = self.parse_expr()
        return self._finish(A.ParamStmt(t.line, t.col, name=nm, kind=kind, domain=domain, default=default))

    def parse_animate(self) -> A.Node:
        # animate <name> [over] [<range>] [loop|pingpong|once]
        t = self.next()  # animate
        nm = self.parse_axis_name()
        saw_over = self.at_word("over")
        if saw_over:
            self.next()
            if not self._starts_domain(True):
                pk = self.peek()
                raise ParseError(f"`over` takes a range: `over 0..1`, not '{pk.val or pk.kind}'",
                                 pk.line, pk.col)
        domain = None
        # a range domain starts with a number / '(' / '√' / unary '-', or — right
        # after an explicit `over` — a bound-range NAME (`over dom`, §3.6). It parses
        # with juxtaposition SUPPRESSED (`_domain_expr`), so a trailing mode word or
        # keyarg is never swallowed into a call.
        if self._starts_domain(saw_over):
            domain = self._domain_expr(bare=not saw_over)
        # the mode word (loop/pingpong/once), the `over <range>` domain, and the colon
        # args (period:/rate:/ease:, §9) may appear in ANY order — agents shouldn't have
        # to remember a fixed slot order (`… pingpong over 0..1` reads as naturally as
        # `… over 0..1 pingpong`).
        mode = ""
        period = rate = ease = None
        while True:
            pk = self.peek()
            if pk.kind == "IDENT" and pk.val in ANIM_MODES:
                mode = self.next().val
            elif pk.kind == "KEYARG" and pk.val in ANIM_KEYARGS:
                key = self.next().val
                val = self.parse_postfix_or_block()
                if self.at_sym("|>"):
                    raise ParseError(pipe_after_clause_msg(key),
                                     self.peek().line, self.peek().col)
                if key == "period":
                    period = val
                elif key == "rate":
                    rate = val
                else:
                    ease = val
            elif domain is None and self.at_word("over"):
                self.next()
                domain = self._domain_expr()          # `… loop over dom` — bound name ok
            elif domain is None and self._starts_domain(False):
                domain = self._domain_expr(bare=True)  # a bare literal range after the mode
            else:
                break
        return self._finish(A.AnimateStmt(t.line, t.col, name=nm, domain=domain, mode=mode,
                             period=period, rate=rate, ease=ease))

    def _starts_domain(self, allow_name: bool) -> bool:
        """Does the next token begin an animate range-domain? Two disjoint start-sets
        (GRAMMAR_SPEC §3.2). After an explicit `over` (`allow_name`) ANY range
        expression is admitted: NUM / √ / - / ( or a bound-range NAME (`over dom`). A
        BARE (over-less) domain's start-set is NUM / √ / - ONLY — not `(` (retired,
        §7.10) and not a name (ambiguous with the next statement, no newline
        significance yet); and it must derive a genuine range (bare_range's mandatory
        `..`, enforced in `_domain_expr(bare=True)`)."""
        pk = self.peek()
        if allow_name:
            if pk.kind == "NUM" or (pk.kind == "SYM" and pk.val in ("(", "√", "-")):
                return True
            return pk.kind == "IDENT" and pk.val not in ANIM_MODES
        return pk.kind == "NUM" or (pk.kind == "SYM" and pk.val in ("√", "-"))

    def _domain_expr(self, bare: bool = False) -> A.Node:
        """Parse an animate range-domain with juxtaposition suppressed (§3.6). A BARE
        (over-less) domain MUST be a genuine range — `bare_range ::= add_expr '..'
        add_expr`, the mandatory `..` (§3.2, red-team F2). Without this a scalar
        (`animate x 5`) or a stray operator (`rate: base - trim` → phantom domain
        `-trim`) would silently become a fabricated domain item — the spaced-token
        reparse class the freeze exists to kill."""
        self._no_juxt += 1
        try:
            node = self.parse_expr()
        finally:
            self._no_juxt -= 1
        if bare and not isinstance(node, A.Range):
            raise ParseError(
                "a bare animate domain must be a range — write `lo..hi`, or for an "
                "expression-valued domain use `over <range>`",
                node.line, node.col)
        return node

    def parse_domain(self) -> A.Node:
        t = self.peek()
        if self.at_sym("<"):
            self.next()
            items = []
            if not self.at_sym(">"):
                items.append(self.parse_add())   # not parse_expr: '>' must close the set
                while self.at_sym(","):
                    self.next(); items.append(self.parse_add())
            self.expect_sym(">")
            return A.ChoiceSet(t.line, t.col, items=items)
        # range lo..hi
        return self.parse_expr()  # will be a Range

    def parse_let(self) -> A.Node:
        t = self.next()  # let
        nm = self.peek()
        if nm.kind == "KEYARG":
            name = nm.val; self.next(); ann = self.parse_ann()
        else:
            name = self.expect_kind("IDENT").val
            ann = None
            if self.at_sym(":"):
                self.next(); ann = self.parse_ann()
        self.expect_sym("=")
        return self._finish(A.LetStmt(t.line, t.col, name=name, ann=ann, expr=self.parse_expr()))

    def parse_ann(self) -> str:
        # a type annotation head: a Sort name (Solid/Surface/Frame/Group/Path/Distance/...)
        tk = self.peek()
        if tk.kind in ("SORT", "IDENT"):
            self.next()
            return tk.val
        raise ParseError("expected a type after ':'", tk.line, tk.col)

    def parse_fn(self) -> A.Node:
        t = self.next()  # fn
        name = self.expect_kind("IDENT").val
        self.expect_sym("(")
        params, defaults = [], {}
        while not self.at_sym(")") or params:
            nm, ann = self.parse_fn_param()
            params.append((nm, ann))
            if self.at_sym("="):
                self.next(); defaults.setdefault(nm, self.parse_expr())
            if not self.at_sym(","):
                break
            self.next()
        self.expect_sym(")")
        ret = None
        if self.at_sym(":"):
            self.next(); ret = self.parse_ann()
        self.expect_sym("=")
        if self.at_sym("{"):
            self.next()                       # {
            body = self.parse_block_inner()
            self.expect_sym("}")
        else:
            body = self.parse_expr()
        return self._finish(A.FnStmt(t.line, t.col, name=name, params=params, ret=ret, body=body,
                                     defaults=defaults))

    # locals (`let`/`fn`) + one result expression, between an already-consumed
    # `{` … `}` (a fn block body, or a closure body after `->`). The result is
    # introduced by the `result` keyword: the grammar is keyword-delimited with
    # greedy application, so a bare trailing expression is ambiguous against the
    # previous binding's RHS — `result` is the unambiguous delimiter (and reads
    # as what it is, a function's result). It is reserved ONLY inside a block
    # body (self._block_depth), so elsewhere `result` is a free identifier.
    # Shape-level statements are rejected: a fn/closure denotes a VALUE, never
    # an output node, so it can't introduce a `part`/`emit`/etc. (keeps emit
    # purely shape-scoped). With no locals the leading `result` is OPTIONAL —
    # `{ result X }` and bare `{ X }` parse identically (no Block wrapper,
    # since there is nothing to sequence before the expression) — but if
    # written it is still CONSUMED as the keyword, not left to fall through
    # to `parse_expr` (which used to misread it as an ordinary identifier and
    # then choke on the trailing X — see RESEARCH.md).
    BLOCK_FORBIDDEN = {"part", "param", "anchor", "surface", "joint",
                       "attach", "emit", "import", "where"}
    def parse_block_inner(self) -> A.Node:
        self._block_depth += 1
        try:
            stmts = []
            self._skip_newlines()
            while self.at_word("let", "fn"):
                stmts.append(self.parse_let() if self.at_word("let") else self.parse_fn())
                self._end_stmt()
            pk = self.peek()
            if self.at_word(*self.BLOCK_FORBIDDEN):
                raise ParseError(
                    f"a {{}} body allows only `let`/`fn` locals and a result "
                    f"expression; '{pk.val}' is a shape-level statement", pk.line, pk.col)
            if self.at_word("result"):
                self.next()   # result — mandatory once there are locals (else ambiguous
                              # against the last binding's RHS); OPTIONAL with none (a
                              # singleton `{ result X }` reads the same as bare `{ X }`)
            elif stmts:
                raise ParseError(
                    "locals in a {} body must be followed by `result <expression>` "
                    "(the block's result)", pk.line, pk.col)
            if self.at_sym("}"):
                raise ParseError("a {} body must end in a result expression",
                                 pk.line, pk.col)
            result = self.parse_expr()
            self._skip_newlines()   # allow a trailing newline before the closing `}`
        finally:
            self._block_depth -= 1
        if not stmts:
            return result
        return self._finish(A.Block(result.line, result.col, stmts=stmts, result=result))

    def parse_fn_param(self):
        tk = self.peek()
        if tk.kind == "KEYARG":
            self.next(); ann = self.parse_ann(); return (tk.val, ann)
        nm = self.expect_kind("IDENT").val
        ann = None
        if self.at_sym(":"):
            self.next(); ann = self.parse_ann()
        return (nm, ann)

    def parse_joint(self) -> A.Node:
        t = self.next()  # joint
        name = self.expect_kind("IDENT").val
        self.expect_sym("=")
        jk = self.peek()
        if not self.at_word(*vocab.joint_kind_words()):
            words = vocab.joint_kind_words()
            listing = ", ".join(f"'{w}'" for w in words[:-1]) + f" or '{words[-1]}'"
            raise ParseError(f"joint must be {listing}", jk.line, jk.col)
        jkind = self.next().val
        # `<kind> <part> [on …] to:… [-> …]` — the target part follows the kind directly.
        # (The old `<kind> of <part>` alias was retired after the burndown, §4; `of` now
        # belongs only to distribution blocks. A stray `of` here reads as the target name
        # and then trips on the next token, so it surfaces as a normal parse error.)
        of_expr = self.parse_postfix()
        on_expr = None
        if self.at_word("on"):
            self.next(); on_expr = self.parse_postfix()
        to_expr = None
        by_expr = None
        reversed_flag = False
        # `to:` anchor / `by:` mount port / bare `reversed`, any order — the
        # `by:` slot makes the joint a MOUNT (seats the subject exactly like
        # `attach … by:` — same mate — then adds the DOF about the port normal);
        # `reversed` flips the DOF sense (the sign is a free authoring param,
        # plan D8; same grammatical slot as attach's bare `flip`).
        while True:
            tk = self.peek()
            if tk.kind == "KEYARG" and tk.val == "to":
                self.next(); to_expr = self.parse_postfix()
            elif tk.kind == "KEYARG" and tk.val == "by":
                self.next(); by_expr = self.parse_postfix()
            elif self.at_word("reversed"):
                self.next(); reversed_flag = True
            elif self.at_word("to"):
                raise ParseError("joint anchor uses the colon form `to:<anchor>` "
                                 "(e.g. `hinge door to:hinge_axis`), not a bare `to`",
                                 tk.line, tk.col)
            else:
                break
        # -> freed DOF, either:
        #   param   form:  -> name: kind in domain = default   (independent search/rig knob)
        #   derived form:  -> name = expr                       (coupled: a let of driver params)
        dof_name = dof_kind = ""; dof_domain = dof_default = dof_expr = None
        if self.at_sym("->"):
            self.next()
            nt = self.peek()
            named = nt.kind == "KEYARG" or self.peek(1).val == ":"
            if nt.kind == "KEYARG":            # `name:` glued -> param form
                dof_name = self.next().val
                dof_kind = self.kind_name()
                if self.at_word("in"):
                    self.next(); dof_domain = self.parse_domain()
                if self.peek().kind == "KEYARG" and self.peek().val == "rest":  # POST-FREEZE default
                    self.next(); dof_default = self.parse_expr()
            else:
                dof_name = self.expect_kind("IDENT").val
                if self.at_sym(":"):           # param form: name : kind in domain rest: default
                    self.next()
                    dof_kind = self.kind_name()
                    if self.at_word("in"):
                        self.next(); dof_domain = self.parse_domain()
                    if self.peek().kind == "KEYARG" and self.peek().val == "rest":  # POST-FREEZE default
                        self.next(); dof_default = self.parse_expr()
                elif self.at_sym("="):         # derived form: name = expr (coupling, unchanged)
                    self.next(); dof_expr = self.parse_expr()
            if named and self.at_sym("="):
                v = self.peek(1)
                raise ParseError(dof_value_msg(v.val if v.kind == "NUM" else "…"),
                                 self.peek().line, self.peek().col)
        # `spin` is a hinge whose DOF defaults to a full-turn (cyclic) angle: a
        # continuous axle.  An omitted DOF defaults to one named after the joint;
        # an independent DOF with no domain defaults to 0..tau.  (jkind stays
        # "spin" here so parse_shape can add the default `loop` animation if none
        # is given; it is rewritten to "hinge" there — downstream sees a hinge.)
        if jkind in vocab.JOINT_KIND_SUGAR:            # `spin`: a cyclic-axle hinge
            if dof_name == "" and dof_expr is None:
                dof_name = name
            if dof_expr is None:                       # independent DOF defaults
                if dof_kind == "":
                    dof_kind = "angle"
                if dof_domain is None:
                    dof_domain = A.Range(t.line, t.col,
                                         lo=A.Num(t.line, t.col, val=0.0),
                                         hi=A.Name(t.line, t.col, id="tau"))
        # `travel` moves a part ALONG a path; its DOF is an arc-length fraction, so
        # an independent DOF defaults to `ratio in 0..1` (the existing [0,1] kind —
        # reparam-robust, matches `@t`).  A coupled `-> name = expr` stays as-is.
        if jkind == "travel" and dof_expr is None:
            if dof_kind == "":
                dof_kind = "ratio"
            if dof_domain is None:
                dof_domain = A.Range(t.line, t.col,
                                     lo=A.Num(t.line, t.col, val=0.0),
                                     hi=A.Num(t.line, t.col, val=1.0))
        return self._finish(A.JointStmt(t.line, t.col, name=name, jkind=jkind, of=of_expr,
                           on=on_expr, to=to_expr, by=by_expr, reversed=reversed_flag,
                           dof_name=dof_name, dof_kind=dof_kind, dof_domain=dof_domain,
                           dof_default=dof_default, dof_expr=dof_expr))

    def parse_attach(self) -> A.Node:
        t = self.next()  # attach
        shape = self.parse_postfix()
        to = by = at = roll = None
        flip = False
        while True:
            tk = self.peek()
            if tk.kind == "KEYARG" and tk.val == "to":
                self.next(); to = self.parse_postfix()
            elif tk.kind == "KEYARG" and tk.val == "by":
                self.next(); by = self.parse_postfix()
            elif tk.kind == "KEYARG" and tk.val == "at":
                self.next(); at = self.parse_postfix()
            elif tk.kind == "KEYARG" and tk.val == "roll":
                self.next(); roll = self.parse_postfix()
            elif self.at_word("flip"):
                self.next(); flip = True
            else:
                break
        return self._finish(A.AttachStmt(t.line, t.col, shape=shape, to=to, by=by, at=at, roll=roll, flip=flip))

    def parse_finish(self) -> A.Node:
        # finish <region> with:<material> [uv:box|triplanar|generated]
        # Target + material parse as single postfix terms (like `attach`): a part
        # name, `part.front`/`.back`, `mod.steel`, or a PARENTHESISED selector /
        # inline constructor — so the `with:`/`uv:` clauses are never swallowed as
        # juxtaposed args of a greedy call head.
        t = self.next()  # finish
        target = self.parse_postfix()
        material = None
        uv = ""
        inside = None
        while True:
            tk = self.peek()
            if tk.kind == "KEYARG" and tk.val == "with":
                self.next(); material = self.parse_postfix()
            elif tk.kind == "KEYARG" and tk.val == "inside":
                self.next(); inside = self.parse_postfix()
            elif tk.kind == "KEYARG" and tk.val == "uv":
                self.next(); uv = self.expect_kind("IDENT").val
            else:
                break
        # POST-FREEZE: a missing `with:` is a PERMISSIVE PARSE + shared-checker
        # reject (E-FINISH-NOWITH), not a parse error — `finish g` keeps a live
        # FinishStmt (material=None) so an editor mid-edit still has the node and
        # can complete the `with:` clause (the recovery argument). The classify
        # table (spec) puts this in the checker layer.
        return self._finish(A.FinishStmt(t.line, t.col, target=target, material=material, uv=uv,
                                         inside=inside))

    def parse_break(self) -> A.Node:
        # break <part | [parts] | all> with:fracture(…): the parts break along one set of cracks
        t = self.next()  # break
        target = self.parse_postfix()
        tk = self.peek()
        if tk.kind != "KEYARG" or tk.val != "with":
            raise ParseError(vocab.BREAK_SYNTAX, t.line, t.col)
        self.next()
        return self._finish(A.BreakStmt(t.line, t.col, target=target, fracture=self.parse_postfix()))

    def parse_relief(self) -> A.Node:
        # emboss <mark> depth:<d> [with:<m>]  /  engrave <mark> depth:<d> [with:<m>]
        # Target parses as a single postfix term (like `finish`): the NAME of a
        # charted mark (`surface m = disc r on face @ (u,v)`), so `depth:`/`with:`
        # are never swallowed as juxtaposed args.
        t = self.next()  # emboss | engrave
        target = self.parse_postfix()
        depth = None
        material = None
        while True:
            tk = self.peek()
            if tk.kind == "KEYARG" and tk.val == "depth":
                self.next(); depth = self.parse_postfix()
            elif tk.kind == "KEYARG" and tk.val == "with":
                self.next(); material = self.parse_postfix()
            else:
                break
        # POST-FREEZE: a missing `depth:` is a PERMISSIVE PARSE + shared-checker
        # reject (E-RELIEF-NODEPTH), not a parse error (same recovery rationale as
        # `finish`); the ReliefStmt keeps depth=None for the checker to reject.
        return self._finish(A.ReliefStmt(t.line, t.col, kind=t.val, target=target,
                                         depth=depth, material=material))

    def parse_emit(self) -> A.Node:
        t = self.next()  # emit
        if self.at_sym("["):
            lst = self.parse_list()
            return self._finish(A.EmitStmt(t.line, t.col, items=lst.items, expr=None))
        # emit (expr)
        expr = self.parse_expr()
        return self._finish(A.EmitStmt(t.line, t.col, items=[], expr=expr))

    # ===================== expressions =====================
    def parse_expr(self) -> A.Node:
        outer, self._in_coord = self._in_coord, False
        try:
            return self.parse_range()
        finally:
            self._in_coord = outer

    def parse_range(self) -> A.Node:
        # `..` is left-associative and PERMISSIVE (B1): `a..b..c` parses as
        # `(a..b)..c` = Range(Range…). A chained range is nonsense but the parser
        # builds it so the shared checker can reject it (E-RANGE-CHAIN) — the
        # grammar stays a clean left-assoc production (`pipe ('..' pipe)*`),
        # matching the frozen grammar's RD/GLR twins (no error-forcing greed).
        node = self.parse_pipe()
        while self.at_sym(".."):
            self.next()
            hi = self.parse_pipe()
            node = self._finish(A.Range(node.line, node.col, lo=node, hi=hi))
        return node

    def parse_pipe(self) -> A.Node:
        # `|>` is the LOOSEST binary operator below `..` (spec r7): every infix
        # chain on either side binds first, so `a ∪ b |> f` pipes the WHOLE
        # union — the natural reading ("union these, then f"). The flip's
        # failure mode is deliberate: piping one operand of a chain now needs
        # parens (`a ∪ (b |> f)`), and forgetting them puts the chain INSIDE
        # the pipe's RHS where the checker rejects it loudly (E-ARG/E-SORT) —
        # whereas the old tight binding silently transformed only the last
        # operand (three shipped corpus files carried exactly that bug).
        left = self.parse_or()
        while self.at_sym("|>"):
            self.next()
            right = self.parse_or()
            left = self._finish(A.Pipe(left.line, left.col, left=left, right=right))
        return left

    def parse_or(self) -> A.Node:
        left = self.parse_and()
        while True:
            t = self.peek()
            if t.kind == "SYM" and t.val in BINOPS_OR:
                op = self.next().val
            else:
                break
            right = self.parse_and()
            left = self._finish(A.Bin(left.line, left.col, op=op, left=left, right=right))
        return left

    def parse_and(self) -> A.Node:
        left = self.parse_cmp()
        while True:
            t = self.peek()
            if t.kind == "SYM" and t.val == "∩":
                op = self.next().val
            else:
                break
            right = self.parse_cmp()
            left = self._finish(A.Bin(left.line, left.col, op=op, left=left, right=right))
        return left

    def parse_cmp(self) -> A.Node:
        left = self.parse_add()
        if self.peek().kind == "SYM" and self.peek().val in CMP:
            op = self.next().val
            right = self.parse_add()
            left = self._finish(A.Bin(left.line, left.col, op=op, left=left, right=right))
            # POST-FREEZE: comparison is NON-ASSOCIATIVE — no Python-style `a < b < c`
            # chains (which read as one thing but mean another). Spell it `a < b and b < c`.
            if self.peek().kind == "SYM" and self.peek().val in CMP:
                nt = self.peek()
                raise ParseError(
                    f"comparison is non-associative — `a {op} b {nt.val} c` chains are not "
                    f"allowed; write `a {op} b and b {nt.val} c`", nt.line, nt.col)
        return left

    def parse_add(self) -> A.Node:
        left = self.parse_mul()
        while self.peek().kind == "SYM" and self.peek().val in ("+", "-"):
            op = self.next().val
            right = self.parse_mul()
            left = self._finish(A.Bin(left.line, left.col, op=op, left=left, right=right))
        return left

    def parse_mul(self) -> A.Node:
        left = self.parse_app()
        while self.peek().kind == "SYM" and self.peek().val in ("*", "/"):
            op = self.next().val
            right = self.parse_app()
            left = self._finish(A.Bin(left.line, left.col, op=op, left=left, right=right))
        return left

    def starts_arg(self) -> bool:
        t = self.peek()
        if t.kind in ("NUM",):
            return True
        if t.kind == "KEYARG":
            return True
        if t.kind == "SORT":
            return True
        if t.kind == "SYM" and t.val in ("(", "[", "∂", "∅", "√", "-"):
            return True
        if t.kind == "IDENT":
            # an identifier starts an arg unless it is a clause word handled elsewhere
            return True
        return False

    def parse_app(self, at: bool = True) -> A.Node:
        """`at` is False for the operand of `∂`: `∂ p @ t` is `(∂ p) @ t` (GRAMMAR_SPEC §3.6)."""
        head = self.parse_postfix()
        # POST-FREEZE: application is parenthesised — parse_postfix has already
        # consumed the whole call (`head(a, b)`). All that can follow a head is a
        # trailing CLAUSE (`on`/`of`/`along`/`from`/`with`), which promotes a bare
        # Name/member to a Call; juxtaposed positional/named args are retired. With
        # no clause, a bare Name/member stays a reference. Inside a range-domain
        # expr (`_no_juxt`) not even clauses apply (`over dom loop` = dom + mode), and a
        # coordinate takes none (`at_coord`, GRAMMAR_SPEC §3.6).
        clauses = not self._no_juxt and not self._in_coord
        if clauses and isinstance(head, A.Name):
            call = A.Call(head.line, head.col, head=head.id)
            self._gather_clauses(call)
            self._finish(call)
            node = call if (call.clause_expr or call.blocks) else head
        elif clauses and isinstance(head, A.FieldAcc):
            call = A.Call(head.line, head.col, head="@apply", pos=[head])
            self._gather_clauses(call)
            self._finish(call)
            node = call if (call.clause_expr or call.blocks) else head
        elif clauses and isinstance(head, A.Call):
            t = self.peek()
            if (head.head in SIGN_HEADS and t.kind == "IDENT"
                    and t.val in self._FOLLOW_CLAUSE_WORDS):
                raise ParseError(sign_clause_msg(head.head, t.val), head.line, head.col)
            self._gather_clauses(head)
            node = head
        elif clauses and self.at_word("on") and (
                isinstance(head, A.Pipe) or isinstance(head, A.Bin) and head.op in ("∪", "∩", "∖")):
            # `(a ∖ b) on face`: a shape in parentheses is a mark (GRAMMAR_SPEC §3.6)
            call = A.Call(head.line, head.col, head="@apply", pos=[head])
            self._gather_clauses(call)
            node = self._finish(call)
        else:
            node = head
            t = self.peek()
            if clauses and t.kind == "IDENT" and t.val in self._FOLLOW_CLAUSE_WORDS:
                raise ParseError(stray_clause_msg(t.val), t.line, t.col)
        # postfix @ coord (evaluation) binds after application
        while at and self.at_sym("@") and not self._in_coord:
            self.next()
            coord = self.parse_at_coord()
            node = self._finish(A.At(node.line, node.col, base=node, coord=coord))
        if not self._no_juxt:
            self._reject_juxtaposition(node)
        return node

    # Tokens that may legally follow a complete operand (application + clauses
    # + @-coord chain, §3.6-3.7), so must NOT trip the juxtaposition check
    # below: the clause vocabulary (CLAUSE_BLOCK/CLAUSE_EXPR/`on` — normally
    # already consumed by `_gather_clauses` when the head is callable-shaped,
    # but re-checked here for the rare literal head the grammar's
    # `postfix ::= atom postfix_op*` also permits a trailing clause on), the
    # next statement's keyword (STMT_KW — without this, a missing-NEWLINE
    # run-on like `part p = cube(1) part q = …` would be misdiagnosed as a
    # missing-paren call instead of `_end_stmt`'s one-statement-per-line
    # error). Everything else
    # — SYM operators, NEWLINE/EOF/`)`/`]`/`}`/`,` — already falls through
    # untouched because it isn't IDENT/KEYARG/NUM/SORT/a spaced `(`/`[`.
    _FOLLOW_CLAUSE_WORDS = CLAUSE_BLOCK | CLAUSE_EXPR | {"on"}

    # A node shape that can legally take more postfix (a further call/subscript/
    # clause/@-coord) — i.e. it denotes something CALLABLE/APPLICABLE, not a
    # plain value. Used only to classify the node already built (a type check,
    # not a backward token scan — no lookback, no per-head table).
    _CALLABLE_NODE = (A.Name, A.FieldAcc)

    def _reject_sign_word(self, before: str = ""):
        """`a union b`, and `boundary a` when `before` is the bare name `boundary`: the
        words of the operators are functions."""
        t = self.peek()
        operand = (t.kind in ("IDENT", "NUM", "SORT", "STR")
                   or t.kind == "SYM" and t.val in ("(", "[", "∅", "∂", "√"))
        word = before if before in SIGN_HEADS and operand else t.val
        if operand and word in SIGN_HEADS and (word == before or word != "boundary"):
            raise ParseError(sign_word_msg(word), t.line, t.col)

    def _reject_sign_line(self):
        """The same for a line that starts with the word. A call there is written right, and
        the fault is its place."""
        if not (self.peek(1).val == "(" and not self.peek(1).ws):
            self._reject_sign_word()

    def _reject_juxtaposition(self, node: A.Node):
        """POST-FREEZE: application is parenthesised (§3.7). Two DISTINCT
        retired-grammar shapes are caught here, head-agnostic in both —
        keyed on the absence of a `(`/on what precedes, never on which head
        was written, so neither has per-head tailoring or lookback:

        1. A complete operand followed by a token that would have STARTED an
           argument under the retired juxtaposition grammar (a bare IDENT,
           the `name:` KEYARG form, NUM, SORT, or a SPACED `(`/`[`) — a call
           missing its parentheses (`rotate pi/2 (0,0,1)`).
        2. A GLUED `(`/`[` attached to a node that is not itself
           callable/applicable (`_CALLABLE_NODE`) — e.g. a parenthesised
           arithmetic expression, a vector/list literal, a bare number — is a
           value with an argument list glued on (`(0.5/2)(1,2,3)`,
           `(1,2,3)(4)`). This is NOT a split compound argument (that framing,
           `_compound_arg_error`, and its per-head `_ARG_SPLIT_HINT` table are
           retired) — a value simply cannot be applied; only a call's own
           head has parentheses. (A GLUED `(`/`[` after a `_CALLABLE_NODE` is
           never seen here — `parse_postfix` already consumed it as the next
           call/subscript. A second call on a call, `cube(1)(2)`, is a value too.)

        The DOF `rest:` clause (§3.4, `dof_dom ::= kind_name ('in' domain)?
        ('rest:' expr)?`) is the one place a KEYARG legally follows a bare
        domain expr with no parens, so rule 1 excludes it explicitly."""
        t = self.peek()
        if t.kind == "KEYARG" and t.val == "rest":
            return
        if t.kind == "IDENT" and (t.val in self._FOLLOW_CLAUSE_WORDS
                                   or t.val in STMT_KW):
            return
        self._reject_sign_word(node.id if isinstance(node, A.Name) else "")
        if (t.kind in ("IDENT", "KEYARG", "NUM", "SORT")
                or (t.kind == "SYM" and t.val in ("(", "[") and t.ws)):
            disp = f"{t.val}:" if t.kind == "KEYARG" else (t.val or t.kind)
            raise ParseError(
                f"unexpected {disp!r}: arguments go in parentheses — write "
                f"`head(a, b)` or `head(k: v)`.",
                t.line, t.col)
        if (t.kind == "SYM" and t.val in ("(", "[") and not t.ws
                and (not isinstance(node, self._CALLABLE_NODE)
                     or isinstance(node, A.Call) and node.head in SIGN_HEADS)):
            raise ParseError(applied_value_msg(t.val), t.line, t.col)

    def _gather_clauses(self, call: A.Call):
        """POST-FREEZE clause attachment for a parenthesised call head. Same
        clause vocabulary + operand rules as `_gather_args` (which folds clauses
        and juxtaposed args together for a bare Name head), but WITHOUT gathering
        juxtaposed positional args — those are retired at the freeze."""
        while True:
            t = self.peek()
            if t.kind == "IDENT" and t.val in CLAUSE_BLOCK:
                self.next()
                if self.at_sym("{"):
                    call.blocks[t.val] = self.parse_closure()
                else:
                    call.clause_expr[t.val] = self.parse_postfix()
                continue
            if t.kind == "IDENT" and t.val in CLAUSE_EXPR:
                self.next()
                if t.val == "with" and self.at_sym("{"):
                    raise ParseError(
                        "`with { … }` is no longer a body block — use `of { … }`. "
                        "`with` now only names an APPLIED RESOURCE: `finish <r> with:<m>`, "
                        "`connect a b with <strut>`.", t.line, t.col)
                call.clause_expr[t.val] = self.parse_postfix()
                continue
            if t.kind == "IDENT" and t.val == "on":
                self.next()
                call.clause_expr["on"] = self.parse_postfix()
                continue
            break

    def _gather_args(self, call: A.Call):
        while True:
            t = self.peek()
            # clauses. A clause operand parses at application level (parse_app), NOT
            # parse_pipe: a trailing `|>` belongs to the ENCLOSING call, so
            # `sweep p along rail |> move v` pipes the whole swept tube, not the rail
            # (matching how `∪`/`+` after a clause already bind outward). A clause
            # operand that is itself piped must be parenthesised: `along (rail |> r)`.
            if t.kind == "IDENT" and t.val in CLAUSE_BLOCK:
                self.next()
                if self.at_sym("{"):
                    call.blocks[t.val] = self.parse_closure()
                else:
                    call.clause_expr[t.val] = self.parse_postfix()
                continue
            if t.kind == "IDENT" and t.val in CLAUSE_EXPR:
                self.next()
                if t.val == "with" and self.at_sym("{"):
                    raise ParseError(
                        "`with { … }` is no longer a body block — use `of { … }`. "
                        "`with` now only names an APPLIED RESOURCE: `finish <r> with:<m>`, "
                        "`connect a b with <strut>`.", t.line, t.col)
                call.clause_expr[t.val] = self.parse_postfix()
                continue
            # `on <host>` — the detail/surface host (a bare value, no arg gathering)
            if t.kind == "IDENT" and t.val == "on":
                self.next()
                call.clause_expr["on"] = self.parse_postfix()
                continue
            # `rest:` is the POST-FREEZE DOF-default marker (it replaced the `=`
            # that used to stop arg-gathering here); it is never a named arg, so a
            # domain's trailing atom must not absorb it (`angle in 0..tau rest: 0`
            # → the `tau` Name stops, `rest: 0` returns to parse_joint as default).
            if t.kind == "KEYARG" and t.val == "rest":
                break
            # colon-form named arg
            if t.kind == "KEYARG":
                self.next()
                call.named[t.val] = self.parse_postfix_or_block()
                continue
            # (No space-form named args: a named argument is always `name:value`,
            #  handled by the KEYARG branch above; a bare word is positional.)
            # parenthesised argument list:  f(a, b, k:v)  or  cube (a,b,c) vector
            if t.kind == "SYM" and t.val == "(":
                pos, named = self.parse_call_parens()
                call.named.update(named)
                if named or len(pos) <= 1:
                    call.pos.extend(pos)            # arg-list (or single grouped expr)
                else:
                    call.pos.append(self._finish(A.VecLit(t.line, t.col, items=pos)))  # (a,b,c) vector
                continue
            # stop conditions
            if t.kind == "SYM" and t.val in ("|>", "∪", "∩", "∖", "•", "@", "..",
                                             "->", "=", ",", ")", "]", "}", ">",
                                             "<", "<=", ">=", "==", "!=", "*", "/",
                                             "+"):
                break
            # `-` spaced on BOTH sides is binary subtraction (`a - b`), so it
            # stops arg gathering; a glued `-x` (`f -x`, `move -d`) stays a
            # juxtaposed negative argument. Without this `a - b` mis-parsed as
            # the call `a(-b)` (invisible to the type checker, fatal to codegen).
            if t.kind == "SYM" and t.val == "-" and t.ws and self.peek(1).ws:
                break
            if t.kind == "EOF":
                break
            if t.kind == "IDENT" and (t.val in STMT_KW
                                      or (self._block_depth > 0 and t.val == "result")):
                break   # stop at statement keywords and (in a
                        # {} body) the `result` delimiter — don't eat them as args
            # an identifier that is the target of `=` begins the NEXT binding
            # (`… expr⏎  next = …`) — never absorb it as a juxtaposed argument.
            # This is what lets a file hold several top-level definitions after an
            # expression-bodied one (e.g. a lib of `fn`s + `shape`s).
            nx = self.peek(1)
            if (t.kind == "IDENT" and nx.kind == "SYM" and nx.val == "="):
                break
            # positional argument
            if self.starts_arg():
                call.pos.append(self.parse_postfix())
                continue
            break

    def parse_call_parens(self):
        """Parse `( a, b, k:v )` after a call head — positional + named args."""
        self.expect_sym("(")
        pos, named = [], {}
        if not self.at_sym(")"):
            self._call_arg(pos, named)
            while self.at_sym(","):
                self.next()
                if self.at_sym(")"):        # a trailing comma (GRAMMAR_SPEC §3.7)
                    break
                self._call_arg(pos, named)
        self.expect_sym(")")
        return pos, named

    def _call_arg(self, pos, named):
        if self.peek().kind == "KEYARG":
            k = self.next().val
            named[k] = self.parse_expr()
        else:
            pos.append(self.parse_expr())

    def parse_postfix_or_block(self):
        if self.at_sym("{"):
            return self.parse_closure()
        return self.parse_postfix()

    def parse_at_coord(self) -> A.Node:
        # a coordinate: number, (u,v), or range lo..hi or (a..b, c..d). It ends at the
        # next `@`: `S @ A @ B` is `(S @ A) @ B` (§3.6, `unary ('@' at_coord)*`).
        # `parse_expr` opens the operator again inside brackets.
        outer, self._in_coord = self._in_coord, True
        try:
            return self.parse_range()
        finally:
            self._in_coord = outer

    def parse_postfix(self) -> A.Node:
        node = self.parse_atom()
        while True:
            # `name(args)` GLUED (no space before `(`) is a call — distinguishes
            # `deg(45)` (call) from `move (x,y,z)` (juxtaposition + vector).
            if (isinstance(node, (A.Name, A.FieldAcc, A.Subscript))
                    and self.at_sym("(") and not self.peek().ws):
                pos, named = self.parse_call_parens()
                head = node.id if isinstance(node, A.Name) else None
                if head is not None:
                    node = self._finish(A.Call(node.line, node.col, head=head, pos=pos, named=named))
                else:
                    node = self._finish(A.Call(node.line, node.col, head="@apply", pos=[node] + pos, named=named))
                continue
            # `[k]` is a subscript only when single-element (no top-level comma);
            # `[a, b]` is a list literal and belongs to a fresh atom/argument.
            # It is GLUED to its base (GRAMMAR_SPEC §3.6).
            if self.at_sym("[") and not self.peek().ws and not self._bracket_has_comma():
                self.next()
                idx = self.parse_expr()
                self.expect_sym("]")
                node = self._finish(A.Subscript(node.line, node.col, base=node, index=idx))
            elif self.peek().kind == "SYM" and self.peek().val == "." :
                if isinstance(node, A.Num) and self.peek(1).kind == "IDENT":
                    raise ParseError("a number has no field", self.peek().line, self.peek().col)
                self.next()
                nm = self.expect_kind("IDENT").val
                node = self._finish(A.FieldAcc(node.line, node.col, base=node, name=nm))
            else:
                break
        if self.at_sym(*vocab.UNIT_OPS):
            # `parse_atom` took a glued unit after a NUM or a `(expr)`, so the
            # operand here is another form.
            u = self.peek()
            raise ParseError(
                unit_operand_msg(u.val, node.id if isinstance(node, A.Name) else ""),
                u.line, u.col)
        return node

    def _unit_suffix(self, node: A.Node, t: Tok, shown: str) -> A.Node:
        """The postfix unit operator (GRAMMAR_SPEC §3.6): `°` or `◌` GLUED to a NUM
        or to a parenthesized expression. `t` is the first token of the operand and
        `shown` is the operand as the error text writes it. The result is a value,
        so it takes no second unit and no argument list."""
        u = self.peek()
        if not self.at_sym(*vocab.UNIT_OPS):
            return node
        if u.ws:
            raise ParseError(unit_glue_msg(u.val, shown), u.line, u.col)
        self.next()
        node = self._finish(A.Unary(t.line, t.col, op=u.val, operand=node))
        p = self.peek()
        if self.at_sym("(") and not p.ws:
            raise ParseError(applied_value_msg(p.val), p.line, p.col)
        return node

    def _empty_lit(self, t) -> A.Node:
        # POST-FREEZE typed empty: `empty` / `∅`, optionally with a GLUED `(SORT)`
        # (`empty(Solid)`, `∅(Surface)`). The `empty`/`∅` token is already consumed.
        # A spaced sort (`empty Solid`) or spaced paren is retired — a bare
        # `empty`/`∅` (untyped) is still fine.
        srt = None
        if self.at_sym("(") and not self.peek().ws:
            self.next()
            srt = self.expect_kind("SORT").val
            self.expect_sym(")")
        return self._finish(A.EmptyLit(t.line, t.col, sort=srt))

    def parse_atom(self) -> A.Node:
        t = self.peek()
        if t.kind == "NUM":
            self.next()
            if t.val.endswith("%"):     # `20%` → ratio literal 0.2 (sorts as Ratio)
                num = self._finish(A.Num(t.line, t.col, val=float(t.val[:-1]) / 100.0, ratio=True, text=t.val))
            else:
                num = self._finish(A.Num(t.line, t.col, val=float(t.val), text=t.val))
            return self._unit_suffix(num, t, t.val)
        if t.kind == "STR":
            self.next()
            return self._finish(A.Str(t.line, t.col, val=t.val))
        if t.kind == "SYM" and t.val == "-":
            before = self.toks[self.i - 1] if self.i else None
            self.next()
            x = self.peek()
            if x.ws and x.kind not in ("EOF", "NEWLINE"):
                raise ParseError(minus_glue_msg(x, before is not None and before.val == "result"),
                                 t.line, t.col)
            # unary minus binds looser than a glued call/postfix so `-deg(20)`,
            # `-cos(θ)`, `-foo.bar` negate the WHOLE value, not just the head.
            return self._finish(A.Unary(t.line, t.col, op="neg", operand=self.parse_postfix()))
        if t.kind == "SYM" and t.val in ("∂",):
            self.next()
            return self._finish(A.Unary(t.line, t.col, op="∂", operand=self.parse_app(at=False)))
        if t.kind == "SYM" and t.val == "∅":
            self.next()
            return self._empty_lit(t)
        if t.kind == "SYM" and t.val == "√":
            self.next()
            # POST-FREEZE: √ is a WHITESPACE-INSENSITIVE prefix operator — tighter
            # than infix (`√a * b` = `(√a) * b`), looser than postfix (`√x.len` =
            # `√(x.len)`, `√f(2)` = `√(f(2))`), and it nests (`√√2`). Gluedness is
            # now style, not grammar (juxtaposition is retired, so a spaced `√ x`
            # can no longer grab across an argument boundary). `sqrt(x)` is the
            # ASCII twin (`sqrt(x)` stays a Call; the glyph is a unary op).
            operand = self.parse_postfix()
            return self._finish(A.Unary(t.line, t.col, op="√", operand=operand))
        if t.kind == "IDENT" and t.val == "empty":
            self.next()
            return self._empty_lit(t)
        if t.kind == "SYM" and t.val == "(":
            return self.parse_paren()
        if t.kind == "SYM" and t.val == "[":
            return self.parse_list()
        if t.kind in ("IDENT", "SORT"):
            self.next()
            return self._finish(A.Name(t.line, t.col, id=t.val))
        if t.kind == "KEYARG":
            # `name:` is a named-argument LABEL; here it sits where a value is
            # expected, with nothing to label. Fail loud with the fix rather than
            # silently dropping the colon.
            raise ParseError(
                f"'{t.val}:' is a named-argument label but appears where a value is "
                f"expected — there is nothing for it to label. Write '{t.val}' for the "
                f"bare value, or place the `{t.val}: <value>` named argument after a "
                f"call head (e.g. `ring {t.val}:6`).", t.line, t.col)
        if self.at_sym("{"):
            return self._finish(self.parse_closure())
        if self.at_sym(*vocab.UNIT_OPS):
            raise ParseError(unit_no_operand_msg(t.val), t.line, t.col)
        raise ParseError(f"unexpected '{t.val or t.kind}'", t.line, t.col)

    def parse_paren(self) -> A.Node:
        t = self.expect_sym("(")
        items = [self.parse_expr()]
        while self.at_sym(","):
            self.next(); items.append(self.parse_expr())
        self.expect_sym(")")
        if len(items) == 1:
            return self._unit_suffix(items[0], t, "(…)")   # grouping
        return self._finish(A.VecLit(t.line, t.col, items=items))

    def parse_list(self) -> A.ListLit:
        t = self.expect_sym("[")
        items = []
        while not self.at_sym("]"):         # a trailing comma is legal (GRAMMAR_SPEC §3.6)
            items.append(self.parse_expr())
            if not self.at_sym("]"):
                self.expect_sym(",")
        self.expect_sym("]")
        return self._finish(A.ListLit(t.line, t.col, items=items))

    def parse_closure(self) -> A.Closure:
        t = self.expect_sym("{")
        # detect params: look for '->' at brace depth 0 before '}'
        has_arrow = self._scan_arrow()
        params = []
        if has_arrow:
            while not params or not self.at_sym("->"):
                pk = self.peek()
                if pk.kind == "KEYARG":
                    self.next(); ann = self.parse_ann(); params.append((pk.val, ann))
                elif pk.kind == "IDENT":
                    self.next()
                    ann = None
                    if self.at_sym(":"):
                        self.next(); ann = self.parse_ann()
                    params.append((pk.val, ann))
                else:
                    raise ParseError("bad closure parameter", pk.line, pk.col)
                if not self.at_sym("->"):      # `{ i, f -> … }`
                    self.expect_sym(",")
            self.expect_sym("->")
        body = self.parse_block_inner()
        self.expect_sym("}")
        return A.Closure(t.line, t.col, params=params, body=body)

    def _bracket_has_comma(self) -> bool:
        # peek: is the next [...] a comma-bearing list (not a subscript)?
        depth = 0
        j = self.i
        while j < len(self.toks):
            tk = self.toks[j]
            if tk.kind == "SYM" and tk.val in ("[", "(", "{"):
                depth += 1
            elif tk.kind == "SYM" and tk.val in ("]", ")", "}"):
                depth -= 1
                if depth == 0:
                    return False
            elif tk.kind == "SYM" and tk.val == "," and depth == 1:
                return True
            elif tk.kind == "EOF":
                return False
            j += 1
        return False

    def _scan_arrow(self) -> bool:
        depth = 0
        j = self.i
        while j < len(self.toks):
            tk = self.toks[j]
            if tk.kind == "SYM" and tk.val in ("{", "(", "["):
                depth += 1
            elif tk.kind == "SYM" and tk.val in ("}", ")", "]"):
                if tk.val == "}" and depth == 0:
                    return False
                depth -= 1
            elif tk.kind == "SYM" and tk.val == "->" and depth == 0:
                return True
            elif tk.kind == "EOF":
                return False
            j += 1
        return False


# The two limits on the depth of one expression. `parser.rs` (`MAX_BRACKETS`,
# `MAX_OPERATORS`) holds the same values. The deepest corpus program has 12 open
# brackets and 24 operators. Every pass over a tree recurses once per level, so
# without a limit a deep source ended the Rust process with a stack overflow, and
# an abort in the browser ends the wasm instance.
MAX_BRACKETS = 64
MAX_OPERATORS = 500
# A tree at both limits needs about 12 Python frames per bracket and 6 per operator.
_RECURSION_LIMIT = 10000
_DEEP_WORDS = {"of", "on", "along", "from", "with"}


def too_deep_msg(kind: str, depth: int, limit: int) -> str:
    """The text for an expression over a depth limit. `parser.rs` holds the same."""
    return (f"this expression is too deep: {depth} levels of {kind}, and the limit is "
            f"{limit}. Give an inner part of it a name with `let`.")


def _check_depth(toks):
    """Refuse a program with too many open brackets, or with an expression that is
    too many operators deep, before the parser recurses into it.

    The operator depth is an upper bound of the depth of the tree: the operators and
    clause words between two separators (`,` or a statement end), plus the deepest
    operand among them, plus the same count for each bracket pair around it. A bracket
    pair is one level, and so is each further pair on one operand (`f(a)(b)`). A comma in
    the call form of a boolean is an operator: `union(a, b, c)` is `(a ∪ b) ∪ c`."""
    # per open bracket: operators, pairs on this operand, deepest operand, deepest part,
    # and 1 in the call form of a boolean
    levels = [[0, 0, 0, 0, 0]]
    word = False              # the token before is a word of `SIGN_HEADS`
    outside = 0               # the operators of the levels around the innermost one
    brackets, operators = (0, None), (0, None)      # (depth, first token over the limit)
    for t in toks:
        top = levels[-1]
        if t.kind == "NEWLINE" or (t.kind == "SYM" and t.val == ","):
            fold = top[4] if t.kind == "SYM" else 0
            top[:] = [0, 0, 0, max(top[3], top[0] + top[2]) + fold, top[4]]
            if not fold:
                word = False
                continue
        if t.kind == "SYM" and t.val in (")", "]", "}"):
            if len(levels) > 1:
                levels.pop()
                part = max(top[3], top[0] + top[2])
                top = levels[-1]
                outside -= top[0] + top[1]
                top[2] = max(top[2], top[1] + part)
        elif t.kind == "SYM" and t.val in ("(", "[", "{"):
            top[1] += 1
            outside += top[0] + top[1]
            top = [0, 0, 0, 0, int(word and t.val == "(" and not t.ws)]
            levels.append(top)
        elif (t.val in _DEEP_WORDS if t.kind == "IDENT"
              else t.kind == "SYM" and t.val not in (":", "=")):
            top[0] += 1
            if t.val != ".":      # a field access stays on its operand
                top[1] = 0
        d = len(levels) - 1
        brackets = (max(brackets[0], d),
                    brackets[1] or (t if d > MAX_BRACKETS else None))
        word = t.kind == "IDENT" and t.val in SIGN_HEADS
        d = outside + max(top[3], top[0] + max(top[1], top[2]))
        operators = (max(operators[0], d),
                     operators[1] or (t if d > MAX_OPERATORS else None))
    for kind, (depth, t), limit in (("brackets", brackets, MAX_BRACKETS),
                                    ("operators", operators, MAX_OPERATORS)):
        if t is not None:
            raise ParseError(too_deep_msg(kind, depth, limit), t.line, t.col)


def parse(src: str) -> List[A.Node]:
    toks = lex(src)
    _check_depth(toks)
    if sys.getrecursionlimit() < _RECURSION_LIMIT:
        sys.setrecursionlimit(_RECURSION_LIMIT)      # for this pass and the later ones
    stmts = Parser(toks).parse_program()
    return level.mark(stmts) if "hull" in src or "fill" in src else stmts
