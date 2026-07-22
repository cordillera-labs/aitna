#!/usr/bin/env python3
"""
fuzz_sem — randomized Python<->Rust SEMANTIC-CHECKER differential fuzzer.

Where `fuzz_equiv` diffs the Python AST parser against the frozen PEG (a
Python<->Python *parser* check), this diffs the two *checkers*: the Python
reference (`aitna.checker.check_text`, pre-freeze front end) against the Rust
port (`aitna check --json`, post-freeze front end). It reuses `fuzz_equiv`'s
generator wholesale:

    prog  = fuzz_equiv.gen_program(Random(seed))   # a random structurally-valid AST
    src   = emit_postfreeze.emit_program(prog)      # print it as post-freeze source
    py    = check_text(src, improvements=True, notices=True, styles=["all"])
    rs    = aitna check --json <tmpfile>            # subprocess, one JSON envelope
    assert code_multiset(py) == code_multiset(rs)   # after filtering UNPORTED_CODES

The GENERATED AST is independent ground truth (no parser produced it). Because
the source is post-freeze syntax fed to BOTH the pre-freeze reference parser and
the post-freeze Rust parser, the two front ends must agree on the COMMON SUBSET
the generator stays inside; a parse-accept split is a real finding (a generator
gap to constrain, or a genuine parser-port divergence).

The Rust checker does NOT severity-gate — it emits every tier it has ported —
so the reference is run with improvements=True, notices=True, styles=["all"] to
surface I-/N-/S-/W- alongside the hard E- codes, making the comparison
apples-to-apples.

THE COVERAGE LEDGER (`UNPORTED_CODES`): the Rust semantic port does not yet emit
every reference code. Codes the reference emits that Rust has no emission for are
"differential-blind" — a Python-only occurrence is EXPECTED and filtered, not a
failure. This set is Phase-1 scaffolding; the port's Phase 2 strikes codes from
it as they land. The set is re-derived from source on every run (`_derive_
unported`) and checked against the committed constant, printed loudly, so drift
is caught immediately.

Divergence CATEGORIES (each a real finding, not noise):
  parse-mismatch — one front end parsed, the other rejected.
  missing        — Python emitted a PORTED code Rust didn't (a port bug).
  extra          — Rust emitted a code Python didn't.
  count          — same code, different multiplicity (per-site counts).
  rust-more-exhaustive — the DECIDED, kept Gap-#2 divergence (NON-fatal): Rust's
    checker descends into an unknown call's arg/named/pipe subtrees that the
    Python reference's error-recovery stops short of, so on undefined-name-heavy
    programs Rust emits strictly MORE of the same descent-cascade diagnostics
    (E-NAME/E-SORT/E-DOF/W-DOF-UNITS). Rust is deliberately the more exhaustive
    spec here — bucketed so it can't drown genuinely new divergences.

Run:  python3 -m grammar_freeze.fuzz_sem            # 5000 iters
      python3 -m grammar_freeze.fuzz_sem 20000      # N iters
      python3 -m grammar_freeze.fuzz_sem --seed 123 # replay one seed (verbose)
"""
from __future__ import annotations

import json
import os
import re
import subprocess
import sys
import tempfile
from collections import Counter
from random import Random

from aitna import ast as A
from aitna.checker import check_text
from grammar_freeze import emit_postfreeze as E
from grammar_freeze import fuzz_equiv as F

# ------------------------------------------------------------------ repo paths
_HERE = os.path.dirname(os.path.abspath(__file__))
REPO = os.path.dirname(_HERE)
RUST_BIN = os.path.join(REPO, "rust", "target", "debug", "aitna")
CHECKER_PY = os.path.join(REPO, "aitna", "checker.py")
RUST_SRC = os.path.join(REPO, "rust", "aitna-core", "src")

# ------------------------------------------------------------ the coverage ledger
# The differential-blind FILTER (`_filter`): codes whose Python-only occurrence
# is EXPECTED, logged, never a failure. Phase 1 seeded this with the 30 codes the
# Rust port had no emission for; the port has since landed EVERY one — `sem.rs`
# now emits all 30. The 16 soft I-/N- codes and the 6 hard E-PORT/E-REL codes are
# STRUCK from this filter: they emit and agree with the reference (over 3k seeds:
# 0 disagreement; E-REL-SUBJECT 534/534, E-PORT-MISSING 10/10), so the
# differential enforces them directly now — the I-/N- ones through `_filter` (no
# short-circuit), the E- ones through the blind-SKIP path below (they short-
# circuit, so a whole-program skip, not a code filter, is the right handling).
#
# What remains here is exactly the STYLE tier. The differential's Rust oracle is
# `aitna check --json` = `sem::check_in`, which runs STYLES OFF, so it emits no
# `S-*`, while the reference here runs `styles=["all"]`. Every Python `S-*` is
# thus a filtered Python-only occurrence. Un-blinding them needs a decision on
# whether `check --json` should surface the style tier — AND two (S-NAMING,
# S-ANNOTATE) still diverge per-program even when the CLI IS styled (RESEARCH.md).
UNPORTED_CODES = frozenset({
    # S- (8): ported, but the default CLI oracle runs styles OFF, never emits them.
    "S-ANNOTATE", "S-BEVEL", "S-CONSTS", "S-MAGIC", "S-NAMEDARGS", "S-NAMING",
    "S-SMOOTH", "S-SQRT",
})

# Whole-program blind-SKIP set: hard codes that SHORT-CIRCUIT the reference, so a
# program tripping one has downstream diagnostics that are no longer comparable —
# it is skipped, not scored. Unlike the Phase-1 rationale (Rust LACKED the code,
# kept analysing, and diverged downstream), the 6 E-PORT/E-REL codes here ARE now
# ported and short-circuit in BOTH checkers; they agree per-code. They stay
# blind-skipped only because their programs ALSO trip the pre-existing
# E-NAME/E-SORT descent-cascade divergence (the kept `rust-more-exhaustive` gap +
# its reverse) — un-skipping them surfaces THAT separate divergence, not a port
# gap. Retire this set once the cascade is reconciled. NOTE: this is deliberately
# NOT a subset of UNPORTED_CODES (those codes emit + agree, so `_filter` need not
# drop them; the skip happens first regardless).
UNPORTED_HARD = frozenset({
    "E-PORT-DEFAULT", "E-PORT-MISSING", "E-PORT-PLACED", "E-PORT-SUBJECT",
    "E-PORT-VARIANT", "E-REL-SUBJECT",
})


def _py_emitted_codes() -> set:
    """Codes the reference *emits* — `err("...")` calls plus the parse-exception
    handler's `code = "..."` assignments in checker.py."""
    src = open(CHECKER_PY, encoding="utf-8").read()
    codes = set(re.findall(r'err\(\s*"([EINSW]-[A-Z0-9-]+)"', src))
    codes |= set(re.findall(r'code\s*=\s*"([EINSW]-[A-Z0-9-]+)"', src))
    return codes


def _rust_emitted_codes() -> set:
    """Codes the Rust checker *emits* — `.err("...")` / `.err_at(span, "...")` in
    sem.rs plus the `Code::X => "..."` labels in checker.rs. Deliberately does NOT
    count strings that only appear in `sem.rs`'s `HARD` reference list (those are
    aggregated for E-IMPORT, not emitted)."""
    codes = set()
    sem = open(os.path.join(RUST_SRC, "sem.rs"), encoding="utf-8").read()
    # `.err("CODE"` (span defaults to the current node) and `.err_at(span, "CODE"`
    # (span points at a specific child) are both emission sites.
    codes |= set(re.findall(r'\.err\(\s*"([EINSW]-[A-Z0-9-]+)"', sem))
    codes |= set(re.findall(r'\.err_at\(\s*[^,]*,\s*"([EINSW]-[A-Z0-9-]+)"', sem))
    chk = open(os.path.join(RUST_SRC, "checker.rs"), encoding="utf-8").read()
    # `Code::Foo => "E-...",` — the wire labels the AST-shape layer emits.
    codes |= set(re.findall(r'=>\s*"([EINSW]-[A-Z0-9-]+)"', chk))
    # The `S-*` (style) tier has emission sites in `sem.rs`, but the DIFFERENTIAL
    # ORACLE — `aitna check --json` = `sem::check_in` — runs styles OFF, so the
    # CLI never actually emits an `S-*`. The oracle-emitted set therefore EXCLUDES
    # them: they are differential-blind (the reference runs `styles=["all"]`).
    return {c for c in codes if not c.startswith("S-")}


def _derive_unported() -> set:
    """Re-derive the differential-blind ledger from source: reference-emitted
    minus (what the Rust ORACLE emits), minus E-PARSE (reconciled via the parse
    bool). With every non-style code ported and every `S-*` gated off in the CLI
    oracle, this now resolves to exactly the style tier — matching UNPORTED_CODES
    (the 6 hard E-PORT/E-REL codes live in UNPORTED_HARD, not here)."""
    return (_py_emitted_codes() - _rust_emitted_codes()) - {"E-PARSE"}


# ------------------------------------------------------------ checker adapters
def py_codes(src: str):
    """(parsed, Counter[code]) from the reference with every tier surfaced."""
    r = check_text(src, improvements=True, notices=True, styles=["all"])
    return r.parsed, Counter(d.code for d in r.diagnostics)


def _rust_batch(sources):
    """Run `aitna check --json` over a batch of sources in ONE subprocess.
    Returns a list of (parsed, Counter[code]) aligned to `sources` (the command
    prints exactly one JSON envelope line per file, in argument order)."""
    paths, tmpdir = [], tempfile.mkdtemp(prefix="fuzz_sem_")
    for i, src in enumerate(sources):
        p = os.path.join(tmpdir, f"p{i}.aitna")
        with open(p, "w", encoding="utf-8") as f:
            f.write(src)
        paths.append(p)
    try:
        out = subprocess.run(
            [RUST_BIN, "check", "--json", *paths],
            capture_output=True, text=True, check=False,
        )
    finally:
        for p in paths:
            try:
                os.unlink(p)
            except OSError:
                pass
        try:
            os.rmdir(tmpdir)
        except OSError:
            pass
    lines = [ln for ln in out.stdout.splitlines() if ln.strip()]
    if len(lines) != len(sources):
        raise RuntimeError(
            f"rust emitted {len(lines)} envelopes for {len(sources)} files "
            f"(stderr: {out.stderr[:400]!r})"
        )
    res = []
    for ln in lines:
        env = json.loads(ln)
        if env.get("parsed"):
            res.append((True, Counter(d["code"] for d in env["diags"])))
        else:
            res.append((False, Counter()))
    return res


# ------------------------------------------------------------ comparison
def _filter(counter: Counter) -> Counter:
    """Drop differential-blind codes; keep multiplicities of the rest."""
    return Counter({c: n for c, n in counter.items() if c not in UNPORTED_CODES})


# The descent-cascade diagnostic family: the codes Rust's exhaustive infer emits
# on the arg/named/pipe subtrees of an unknown call that Python's recovery skips
# (Gap #2). Kept TIGHT on purpose — a wider set risks masking a real over-emission.
CASCADE_CODES = {"E-NAME", "E-SORT", "E-DOF", "W-DOF-UNITS"}


def classify(py_parsed, py_c, rs_parsed, rs_c):
    """Return a divergence dict or None on agreement.

    dict = {kind, missing, extra, count, blind} where the first non-empty of
    parse-mismatch / missing / count / extra names the reported category (a
    program can trip several; `kind` is the most-severe present)."""
    blind = sorted(c for c in (set(py_c) | set(rs_c)) if c in UNPORTED_CODES)
    if py_parsed != rs_parsed:
        # Direction matters. Python (pre-freeze) is the NARROWER front end: a
        # program it rejects while Rust accepts is the generator straying outside
        # the common subset — expected residue, not a port bug (the sanitizer
        # can't cover every corner). But a program Python ACCEPTS and Rust
        # REJECTS means the post-freeze parser is stricter than the common subset
        # the reference honours — a real parser-port bug that MUST surface.
        if py_parsed and not rs_parsed:
            return {"kind": "rust-reject",
                    "detail": "python parsed, RUST rejected (port stricter)",
                    "blind": blind}
        return {"kind": "generator-gap",
                "detail": "python (pre-freeze) rejected, rust parsed",
                "blind": blind}
    if not py_parsed:
        # both rejected — agreement (neither produced a comparable code set).
        return None
    # If the reference emitted an unported HARD code, its short-circuit makes the
    # whole program's downstream codes incomparable — skip it (differential-blind).
    if any(c in UNPORTED_HARD for c in py_c):
        return {"kind": "blind-skip",
                "detail": sorted(c for c in py_c if c in UNPORTED_HARD),
                "blind": blind}
    pf, rf = _filter(py_c), _filter(rs_c)
    if pf == rf:
        return None
    missing, extra, count = {}, {}, {}
    for c in set(pf) | set(rf):
        pn, rn = pf.get(c, 0), rf.get(c, 0)
        if pn == rn:
            continue
        if rn == 0:
            missing[c] = pn
        elif pn == 0:
            extra[c] = rn
        else:
            count[c] = (pn, rn)
    # The infer error-cascade divergence (Gap #2 — a DECIDED, kept divergence):
    # Rust's checker descends into an unknown call's arg/named/pipe subtrees that
    # the Python reference's error-recovery stops short of, so on undefined-name-
    # heavy programs Rust emits MORE of the same descent-cascade diagnostics
    # (never fewer, never a different code). Rust is deliberately the more
    # exhaustive spec, so this is NOT a port bug — bucket it non-fatally so it
    # can't drown genuinely new divergences. Recognise it CONSERVATIVELY: only
    # when Python's multiset is a strict subset of Rust's — no `missing`, every
    # divergent code is a descent-cascade code, and Rust emits strictly MORE of
    # each (extra, or count with rust > python). Anything else stays fatal.
    divergent = set(extra) | set(count)
    if (not missing and divergent
            and all(c in CASCADE_CODES for c in divergent)
            and all(rn > pn for pn, rn in count.values())):
        return {"kind": "rust-more-exhaustive", "missing": {}, "extra": extra,
                "count": count, "blind": blind}
    # most-severe category present (missing = a port bug, ranks first)
    if missing:
        kind = "missing"
    elif extra:
        kind = "extra"
    else:
        kind = "count"
    return {"kind": kind, "missing": missing, "extra": extra,
            "count": count, "blind": blind}


# --------------------------------------------------- common-subset sanitizer
# `fuzz_equiv.gen_program` targets the FULL post-freeze grammar (the Rust
# front end). The reference `check_text` uses the older PRE-freeze parser, which
# accepts only a narrower COMMON SUBSET. Feeding raw generated source to
# check_text rejects ~90% (all "generator strayed outside the common subset",
# not port bugs), starving the checker comparison. This sanitizer rewrites a
# generated AST into that common subset so most programs parse under BOTH front
# ends — every rule below was pinned empirically (grammar_freeze probes) to a
# pre-freeze rejection. Each is a documented generator constraint (Slice 2):
#
#   1. EmptyLit sort — post-freeze `empty(Angle)`; pre-freeze has no sorted
#      empty-literal call form (bare `empty` only). Drop the sort.
#   2. Closures as values — post-freeze has first-class `{ x -> … }` closure
#      literals; pre-freeze does not accept a closure in expression position.
#      Replace every Closure with a plain name.
#   3. `param name: Sort` — SORTs are capitalized reserved words post-freeze but
#      the pre-freeze `param` grammar wants a lowercase IDENT kind, so no
#      capital-Sort param round-trips. Rewrite the ParamStmt as a plain `let`.
#   4. Fn param annotations — the reference REQUIRES every `fn` param to carry a
#      sort annotation (§16.1 → E-BIND if missing); the generator makes them
#      optional. Capital-Sort annotations round-trip through both front ends, so
#      ANNOTATE every unannotated param (never strip) to avoid manufacturing a
#      spurious E-BIND that has nothing to do with the semantic port.
#   5. Nested clauses / of-blocks — a call's `on/along/from/with` clause or
#      `of { … }` block only attaches at a statement's top operand in pre-freeze;
#      nested inside a bigger expression it rejects. Strip call clauses/blocks.
#   6. Param-kind joint DOF (`-> d: Sort`) — SORT-casing again; keep the derived
#      DOF form (`-> d = expr`) only.
#   7. Double negation — `- -x` emits glued as `--x`, which the pre-freeze lexer
#      reads as a `--` line comment. Collapse `neg(neg(x))` to `x`.
#   8. Bare-result fn block body — pre-freeze mis-parses `fn f() = { result X }`
#      (a block whose only statement is the result) — it reads `result` as a name
#      (spurious E-NAME) and never sees X's structure, so any diagnostic inside X
#      (e.g. E-RANGE-CHAIN) drops out. Collapse a fn's block body to its bare
#      result expression (`fn f() = X`), which both front ends parse identically.
_NEG = {"neg"}


def _sanitize(node):
    if isinstance(node, list):
        return [_sanitize(n) for n in node]
    if not isinstance(node, A.Node):
        return node
    t = type(node).__name__
    if t == "EmptyLit":                                 # (1)
        node.sort = None
        return node
    if t == "Closure":                                  # (2)
        return A.Name(id="v0")
    if t == "ParamStmt":                                # (3)
        val = node.default if node.default is not None else A.Num(val=1)
        return A.LetStmt(name=node.name, ann=None, expr=_sanitize(val))
    if t == "Unary" and node.op in _NEG and isinstance(node.operand, A.Node) \
            and type(node.operand).__name__ == "Unary" and node.operand.op in _NEG:
        return _sanitize(node.operand.operand)          # (7)
    for f, v in list(vars(node).items()):
        if f in ("line", "col"):
            continue
        if isinstance(v, A.Node):
            setattr(node, f, _sanitize(v))
        elif isinstance(v, list):
            setattr(node, f, [_sanitize(x) for x in v])
        elif isinstance(v, dict):
            setattr(node, f, {k: _sanitize(x) for k, x in v.items()})
    if t == "FnStmt":                                   # (4)
        node.params = [(nm, ann or "Ratio") for nm, ann in node.params]
        if type(node.body).__name__ == "Block":         # (8)
            node.body = node.body.result
    if t == "Call":                                     # (5)
        node.clause_expr = {}
        node.blocks = {}
    if t == "JointStmt" and getattr(node, "dof_kind", None):  # (6)
        node.dof_kind = None
        node.dof_domain = None
        node.dof_default = None
        node.dof_expr = A.Num(val=1)
    return node


# ------------------------------------------------------------ one program
def gen_src(seed: int) -> str:
    prog = [_sanitize(s) for s in F.gen_program(Random(seed))]
    return E.emit_program(prog)


def run_batch(seeds):
    """Yield (seed, src, divergence_or_None) for a batch of seeds."""
    srcs, ok = [], []
    for s in seeds:
        try:
            srcs.append(gen_src(s))
            ok.append(s)
        except Exception as ex:                       # emit crash — skip, report
            yield (s, None, {"kind": "emit-crash",
                             "detail": f"{type(ex).__name__}: {ex}", "blind": []})
    if not srcs:
        return
    rust = _rust_batch(srcs)
    for s, src, (rp, rc) in zip(ok, srcs, rust):
        try:
            pp, pc = py_codes(src)
        except Exception as ex:
            yield (s, src, {"kind": "py-crash",
                            "detail": f"{type(ex).__name__}: {ex}", "blind": []})
            continue
        yield (s, src, classify(pp, pc, rp, rc))


# ------------------------------------------------------------ regressions
# Saved seeds pinning divergences the fuzzer found, so they stay covered even if
# the generator's RNG stream shifts. Mirror of `fuzz_equiv.run_regressions`. Each
# entry is (name, seed); a regression FAILS if that seed now diverges. (Empty
# until the fuzzer earns entries — a clean run adds none.)
_REGRESSION_SEEDS: list = [
    # Gap-#1 (value-binding cycle → E-CONSTR) reproducers the port closed. Each
    # program's ONLY E-CONSTR is a `let`/`part`/`surface` self-cycle the reference
    # emits and the Rust port now matches; before `check_binding_cycles` landed
    # these were `missing E-CONSTR`.
    ("bind-cycle-surface-self", 24232),   # `surface v1 = (… v1[2] …)`
    ("bind-cycle-part-self", 24236),      # `part v0 = v0`
    ("bind-cycle-let-self", 24194),       # `let aa = (aa @ 1.5)..8 ∪ …`
    # Gap-#3 (`where`-must-be-boolean → E-CONSTR, `check_member` WhereStmt) the
    # port closed. A `where` whose predicate infers to any sort other than Bool/Any
    # fires; before this landed these were `missing E-CONSTR`. 24225 is the brief's
    # canonical reproducer (E-CONSTR among other codes); 24973 is a minimal
    # `where empty` whose ONLY code is the where-predicate E-CONSTR (EMPTY ∉
    # {Bool, Any}).
    ("where-predicate-empty-sort", 24973),  # `shape { where empty }`
    ("where-predicate-canonical", 24225),   # `where ∂ -"albedo" >= (…) |> h3`
    # Spin-desugaring cluster the port closed: a bare `spin` joint desugars (in
    # the reference PARSER) to a `hinge` whose DOF defaults to `<joint>: angle in
    # 0..tau` PLUS an implicit `animate <dof> loop`. Missing that desugar, Rust
    # over-emitted E-DOF (the bare spin's freed DOF read as unaccounted) AND
    # missed W-ANIM-DEAD (no implicit channel to analyze). Now matched.
    ("spin-desugar-anim-dead", 25719),      # `spin "lib/parts" on v0 to:empty`
    ("spin-desugar-degenerate-driver", 25966),  # `spin (∂ 100)`
    ("spin-desugar-reversed", 26137),       # `spin empty to:(∂ v1) reversed`
    ("spin-desugar-shadowed-name", 26092),  # `joint v4` shadowed by `let v4`
]


def run_regressions():
    bad = []
    if not _REGRESSION_SEEDS:
        return bad
    seeds = [s for _, s in _REGRESSION_SEEDS]
    results = {s: div for s, _src, div in run_batch(seeds)}
    for name, seed in _REGRESSION_SEEDS:
        div = results.get(seed)
        if div is not None:
            bad.append((name, seed, div))
    return bad


# ------------------------------------------------------------ banner
def _print_ledger_banner():
    derived = _derive_unported()
    committed = set(UNPORTED_CODES)
    print("=" * 70)
    print(f"DIFFERENTIAL-BLIND LEDGER — {len(committed)} style-tier code(s) "
          f"filtered (CLI oracle runs styles OFF); "
          f"{len(UNPORTED_HARD)} hard code(s) blind-SKIPPED:")
    for tier in ("E", "I", "N", "S", "W"):
        row = sorted(c for c in committed if c.startswith(tier + "-"))
        if row:
            print(f"  {tier}-: {', '.join(row)}")
    if UNPORTED_HARD:
        print(f"  skip: {', '.join(sorted(UNPORTED_HARD))}")
    if derived != committed:
        print("  !! LEDGER DRIFT — source-derived set differs from the constant:")
        print(f"     only in source : {sorted(derived - committed)}")
        print(f"     only in constant: {sorted(committed - derived)}")
        print("     (update UNPORTED_CODES; Phase 2 likely ported/added a code)")
    else:
        print("  (verified against source: reference-emitted minus Rust-emitted)")
    print("=" * 70)


def _ensure_binary():
    if not os.path.exists(RUST_BIN):
        print(f"building the Rust CLI ({RUST_BIN} missing)...")
        subprocess.run(
            ["cargo", "build", "-p", "aitna-cli"],
            cwd=os.path.join(REPO, "rust"), check=True,
        )


# ------------------------------------------------------------ driver
def _replay(seed: int) -> int:
    _print_ledger_banner()
    src = gen_src(seed)
    print(f"--- seed {seed} — emitted source ---\n{src}\n--- checkers ---")
    pp, pc = py_codes(src)
    rust = _rust_batch([src])[0]
    rp, rc = rust
    print(f"python: parsed={pp} codes={dict(pc)}")
    print(f"rust  : parsed={rp} codes={dict(rc)}")
    div = classify(pp, pc, rp, rc)
    if div is None:
        print("AGREE" + (f"  (blind-filtered: {sorted(set(pc) & UNPORTED_CODES)})"
                         if set(pc) & UNPORTED_CODES else ""))
        return 0
    print(f"DIVERGE [{div['kind']}] {div}")
    return 1


def main() -> int:
    args = sys.argv[1:]
    _ensure_binary()

    if "--seed" in args:
        seed = int(args[args.index("--seed") + 1])
        return _replay(seed)

    n = int(args[0]) if args and args[0].isdigit() else 5000
    _print_ledger_banner()

    reg = run_regressions()
    for name, seed, div in reg:
        print(f"  [REGRESSION FAIL] {name} (seed {seed}): {div['kind']}")

    base = 0x5E77
    BATCH = 500
    # `generator-gap` (pre-freeze rejected a construct outside the common subset)
    # is EXPECTED residue, not a failure — tallied for visibility only. Every
    # other divergence is a real finding that fails the run.
    NONFATAL = {"generator-gap", "blind-skip", "rust-more-exhaustive"}
    fails = []
    nonfatal = Counter()
    for start in range(0, n, BATCH):
        seeds = [base + i for i in range(start, min(start + BATCH, n))]
        for seed, src, div in run_batch(seeds):
            if div is None:
                continue
            if div["kind"] in NONFATAL:
                nonfatal[div["kind"]] += 1
                continue
            fails.append((seed, div, src))
            if len(fails) <= 25:
                print(f"  [seed {seed}] {div['kind']}: {_short(div)}")

    by = Counter(d["kind"] for _, d, _ in fails)
    print(f"\n=== FUZZ_SEM: {n} programs — {len(fails)} divergence(s); "
          f"non-fatal: {dict(nonfatal)} "
          f"(generator-gap = outside common subset; blind-skip = reference hit "
          f"an unported HARD code; rust-more-exhaustive = kept Gap-#2 descent "
          f"divergence); {len(reg)} regression fail(s) ===")
    if fails:
        print("  by category:", dict(by.most_common()))
        first_seed = fails[0][0]
        print(f"  replay:  python3 -m grammar_freeze.fuzz_sem --seed {first_seed}")
    else:
        print("  clean — every parsed-in-both program agrees outside the "
              "differential-blind ledger.")
    return 0 if not fails and not reg else 1


def _short(div) -> str:
    if "detail" in div:
        return div.get("detail", "")
    bits = []
    if div.get("missing"):
        bits.append(f"missing={div['missing']}")
    if div.get("extra"):
        bits.append(f"extra={div['extra']}")
    if div.get("count"):
        bits.append(f"count={div['count']}")
    return " ".join(bits)


if __name__ == "__main__":
    sys.exit(main())
