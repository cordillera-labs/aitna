"""Shared harness: corpus, tokens-by-line, comment scan, statement units, bracket stack."""
import glob, sys
sys.path.insert(0, __file__.rsplit('/scripts/', 1)[0])
from aitna.lexer import lex
from aitna.parser import parse
from aitna import ast as A

ROOT = __file__.rsplit('/scripts/', 1)[0] + '/'
FILES = sorted(glob.glob(ROOT + 'aitna/**/*.aitna', recursive=True))


def scan_lines(src):
    """Per-line info: comment presence/col, string spans. Mirrors lexer comment/string logic."""
    lines = src.split('\n')
    info = []  # per line: dict(comment_col or None)
    for ln in lines:
        i, n = 0, len(ln)
        ccol = None
        while i < n:
            c = ln[i]
            if c in '"\'':
                q = c; j = i + 1
                while j < n and ln[j] != q:
                    j += 1
                i = j + 1
                continue
            if c == '-' and i + 1 < n and ln[i+1] == '-':
                ccol = i
                break
            i += 1
        info.append({'comment_col': ccol, 'raw': ln})
    return info


class FileModel:
    def __init__(self, path):
        self.path = path
        self.src = open(path).read()
        self.toks = [t for t in lex(self.src) if t.kind != 'EOF']
        self.prog = parse(self.src)
        self.lineinfo = scan_lines(self.src)  # index 0 = line 1
        self.nlines = len(self.lineinfo)
        # tokens by line
        self.byline = {}
        for t in self.toks:
            self.byline.setdefault(t.line, []).append(t)
        # bracket stack state AFTER each line (kind stack of open brackets)
        # stack entries: '(' '[' '{'
        self.stack_after = {}  # line -> tuple(stack)
        # and brace-depth ({-count) after each line and at each token
        st = []
        self.tok_stack = []  # stack snapshot BEFORE each token
        opens = {'(': ')', '[': ']', '{': '}'}
        closes = {')': '(', ']': '[', '}': '{'}
        li = 0
        cur_line = 1
        for t in self.toks:
            while cur_line < t.line:
                self.stack_after[cur_line] = tuple(st)
                cur_line += 1
            self.tok_stack.append(tuple(st))
            if t.kind == 'SYM' and t.val in opens:
                st.append(t.val)
            elif t.kind == 'SYM' and t.val in closes:
                if st and st[-1] == closes[t.val]:
                    st.pop()
        while cur_line <= self.nlines:
            self.stack_after[cur_line] = tuple(st)
            cur_line += 1

    def line_has_code(self, ln):
        return ln in self.byline

    def line_is_blankish(self, ln):
        # no code tokens (blank or comment-only)
        return ln not in self.byline

    def first_tok(self, ln):
        return self.byline[ln][0]

    def last_tok(self, ln):
        return self.byline[ln][-1]

    def brace_depth_after(self, ln):
        return sum(1 for b in self.stack_after[ln] if b == '{')

    def tok_at(self, line, col):
        for t in self.toks:
            if t.line == line and t.col == col:
                return t
        return None

    def tok_index_at(self, line, col):
        for i, t in enumerate(self.toks):
            if t.line == line and t.col == col:
                return i
        return None

    def tok_before(self, line, col):
        """Token immediately preceding position (line,col) in stream order."""
        prev = None
        for t in self.toks:
            if (t.line, t.col) >= (line, col):
                return prev
            prev = t
        return prev


# ---------- statement units ----------

class Unit:
    def __init__(self, node, kind, sl, sc, el, ec, depth=None):
        self.node, self.kind = node, kind
        self.sl, self.sc, self.el, self.ec = sl, sc, el, ec
        self.depth = depth  # brace depth at start token

    def __repr__(self):
        return f"<{self.kind} {self.sl}..{self.el} d{self.depth}>"


def collect_units(fm):
    units = []

    def unit(node, kind):
        u = Unit(node, kind, node.line, node.col, node.end_line, node.end_col)
        units.append(u)
        return u

    def walk_expr(n):
        """find closures / blocks inside an expression"""
        if n is None:
            return
        if isinstance(n, A.Closure):
            handle_block_body(n.body)
            return
        if isinstance(n, A.Block):
            handle_block(n)
            return
        for f in vars(n).values():
            if isinstance(f, A.Node):
                walk_expr(f)
            elif isinstance(f, list):
                for x in f:
                    if isinstance(x, A.Node):
                        walk_expr(x)
            elif isinstance(f, dict):
                for x in f.values():
                    if isinstance(x, A.Node):
                        walk_expr(x)

    def handle_block(b):
        for s in b.stmts:
            stmt_unit(s)
        # result expr: unit starts at the `result` keyword — find it (token before result node
        # should be IDENT 'result'); approximate with the expr node, note keyword line
        unit(b.result, 'block_result')
        walk_expr_children_only(b)

    def walk_expr_children_only(b):
        for s in b.stmts:
            pass  # already walked via stmt_unit
        walk_expr(b.result)

    def handle_block_body(body):
        if isinstance(body, A.Block):
            handle_block(body)
        else:
            # single-expr closure body: the expr is a unit inside the braces
            unit(body, 'closure_expr')
            walk_expr(body)

    def stmt_unit(s):
        if isinstance(s, A.ShapeDef):
            # header unit: from start to the opening '{'
            i = fm.tok_index_at(s.line, s.col)
            j = i
            while j < len(fm.toks) and not (fm.toks[j].kind == 'SYM' and fm.toks[j].val == '{'):
                j += 1
            ob = fm.toks[j]
            units.append(Unit(s, 'shape_header', s.line, s.col, ob.line, ob.col + 1))
            for st in s.body:
                stmt_unit(st)
            return
        kind = type(s).__name__
        unit(s, kind)
        if isinstance(s, A.FnStmt):
            if isinstance(s.body, A.Block):
                handle_block(s.body)
            else:
                # brace-wrapped single-expr body? token before body start == '{' that belongs to fn
                tb = fm.tok_before(s.body.line, s.body.col)
                if tb is not None and tb.kind == 'SYM' and tb.val == '{':
                    unit(s.body, 'fn_block_expr')
                walk_expr(s.body)
        else:
            for f in vars(s).values():
                if isinstance(f, A.Node):
                    walk_expr(f)
                elif isinstance(f, list):
                    for x in f:
                        if isinstance(x, A.Node):
                            walk_expr(x)

    for tl in fm.prog:
        stmt_unit(tl)

    # compute depth at unit start
    for u in units:
        i = fm.tok_index_at(u.sl, u.sc)
        if i is None:
            u.depth = None
        else:
            u.depth = sum(1 for b in fm.tok_stack[i] if b == '{')
    return units


def load_all():
    models = []
    for f in FILES:
        models.append(FileModel(f))
    return models
