"""Task 1: rule A (r2) simulation vs actual parser statement boundaries."""
import sys
sys.path.insert(0, '/tmp/claude-1000/-home-sonic-Projects-Alex-reroute-forge-wt/fc2794e5-dad8-496f-90fa-a016ed7d1192/scratchpad')
from harness import FileModel, collect_units, FILES, ROOT
from collections import Counter, defaultdict

COND2_SYMS = {'+','-','*','/','..','@','<=','>=','==','!=','∪','∩','∖','|>','=','->',','}
COND2_WORDS = {'union','intersect','difference'}
COND3_SYMS = {'|>','->','.','+','-','*','/','..','@','<=','>=','==','!=','∪','∩','∖'}
COND3_WORDS = COND2_WORDS | {'on','of','along','from','over','in','as','reversed','flip','with'}

def cond2(t):
    if t.kind == 'KEYARG':
        return True
    if t.kind == 'SYM' and t.val in COND2_SYMS:
        return True
    if t.kind == 'IDENT' and t.val in COND2_WORDS:
        return True
    return False

def cond3(t):
    if t.kind == 'KEYARG':
        return True
    if t.kind == 'SYM' and t.val in COND3_SYMS:
        return True
    if t.kind == 'IDENT' and t.val in COND3_WORDS:
        return True
    return False

def sig(t):
    return f"{t.kind}:{t.val}"

split_sites = []        # need JOIN, rule A terminates (adjacent lines)
split_gap_sites = []    # need JOIN, but blank/comment line inside statement
absorb_sites = []       # need TERMINATE, rule A joins
cond2_gap_flag = []     # cond2 trailing before a gap (policy-sensitive)
sameline_stmts = []     # two units share a physical line
model_odd = []

total_boundaries = 0
join_boundaries = 0

for path in FILES:
    fm = FileModel(path)
    units = collect_units(fm)
    # fix block_result start to the `result` keyword
    for u in units:
        if u.kind == 'block_result':
            tb = fm.tok_before(u.sl, u.sc)
            if tb is not None and tb.kind == 'IDENT' and tb.val == 'result':
                u.sl, u.sc = tb.line, tb.col
    rel = path[len(ROOT):]
    code_lines = sorted(fm.byline.keys())
    for a, b in zip(code_lines, code_lines[1:]):
        # ground truth
        depth = fm.brace_depth_after(a)
        spanning = [u for u in units if u.depth == depth and u.sl <= a < u.el]
        need_join = bool(spanning)
        # rule A decision
        st = fm.stack_after[a]
        gap = b > a + 1
        if st and st[-1] in '([':
            decision = True
            how = 'cond1'
        elif gap:
            decision = False
            how = 'gap-term'
            if cond2(fm.last_tok(a)):
                cond2_gap_flag.append((rel, a, sig(fm.last_tok(a)), need_join))
        else:
            c2 = cond2(fm.last_tok(a))
            c3 = cond3(fm.first_tok(b))
            decision = c2 or c3
            how = 'cond2' if c2 else ('cond3' if c3 else 'term')
        total_boundaries += 1
        if need_join:
            join_boundaries += 1
        if decision and not need_join and how != 'cond1':
            absorb_sites.append((rel, a, how, sig(fm.last_tok(a)), sig(fm.first_tok(b)),
                                 fm.lineinfo[a-1]['raw'][:70], fm.lineinfo[b-1]['raw'][:70]))
        if decision and not need_join and how == 'cond1':
            model_odd.append((rel, a, 'cond1-join-at-seam?'))
        if (not decision) and need_join:
            u = spanning[0]
            rec = (rel, a, u.kind, sig(fm.last_tok(a)), sig(fm.first_tok(b)),
                   fm.lineinfo[a-1]['raw'][:70], fm.lineinfo[b-1]['raw'][:70])
            (split_gap_sites if gap else split_sites).append(rec)
    # same-line multi-statement check
    byline_units = defaultdict(list)
    for u in units:
        byline_units[(u.depth, u.sl)].append(u)
    seen = set()
    for u in units:
        for v in units:
            if u is v: continue
            if u.depth == v.depth and u.el == v.sl and (u.sl, u.sc) < (v.sl, v.sc):
                key = (rel, u.el)
                if key not in seen:
                    seen.add(key)
                    sameline_stmts.append((rel, u.el, u.kind, v.kind,
                                           fm.lineinfo[u.el-1]['raw'][:80]))

print(f"total inter-codeline boundaries: {total_boundaries}, of which in-statement (must-join): {join_boundaries}")
print(f"\nABSORB sites (rule A joins a real statement boundary): {len(absorb_sites)}")
for s in absorb_sites[:60]:
    print('  ', s)
print(f"\nSPLIT sites, adjacent (must-join but rule A terminates): {len(split_sites)}")
c = Counter((s[3], s[4]) for s in split_sites)
for k, v in c.most_common(40):
    print('   %5d  last=%-16s first=%s' % (v, k[0], k[1]))
print(f"\nSPLIT-GAP sites (blank/comment-only line INSIDE a statement): {len(split_gap_sites)}")
for s in split_gap_sites[:40]:
    print('  ', s)
print(f"\ncond2-trailing-before-gap sites (policy-sensitive): {len(cond2_gap_flag)}")
for s in cond2_gap_flag[:20]:
    print('  ', s)
print(f"\nsame-line consecutive statements: {len(sameline_stmts)}")
for s in sameline_stmts[:40]:
    print('  ', s)
print(f"\nmodel odd: {len(model_odd)}")
for s in model_odd[:10]:
    print('  ', s)
