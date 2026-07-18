# Aitna — Non-Obvious Findings

Living reference for language/implementation details that are surprising, easy to
get wrong, or that bit us once and will again. Each entry is a self-contained
gotcha with the *why* and how to stay faithful to it — especially across the
Python reference (`aitna/`) ↔ Rust core (`rust/aitna-core/`) port, where the two
must agree bug-for-bug.

---

## Values & Types

### BOOL_IS_A_FLOAT: `true`/`false` are numeric values (1.0/0.0), but a `Bool` *type* — two layers that must not be conflated

Aitna has **no distinct boolean value at runtime**. The language denotes geometry,
transforms, and numbers; there is no `if`/branching that needs a real boolean. So
the literals `true`/`false` are just numeric constants:

```python
# aitna/vocab.py
# boolean literals → 1.0 / 0.0 (the checker also accepts them as names).
BOOLS = {"true": 1.0, "false": 0.0}
```

This is a deliberate choice (like C, GLSL, early Lua), **not** a bug. But the
reference keeps a two-layer split, and conflating the layers is the trap:

- **Type layer** — `_inf_Name` (checker.py ~4016) infers `true`/`false` to sort
  **`Bool`** (`T(BOOL)`), so arg-sort checking knows they're the boolean-flavored
  constants (e.g. a `flip:` channel wants a `Bool`, not an arbitrary number).
- **Value layer** — the constant folders `_scalar_folder` (checker.py 2374) and
  `_const` (checker.py 3205) resolve `true`/`false` to the **floats** `1.0`/`0.0`,
  because that *is* the runtime representation.

**Consequence in the folder (this is the subtle part).** Inside `_scalar_folder`,
the **only** thing that produces a genuine Python `bool` is a **comparison
operator** (`<`, `>`, `==`, …). A name (`true`, a const, a param) folds to a
number; arithmetic folds to a number; a comparison folds to a `bool`. This is
exactly what makes W-WHERE-REST precise:

```
where x            # x folds to a NUMBER (e.g. 0.8) → never fires
where a < b        # folds to a real bool → fires only if it's False
```

The fire condition is Python `v is False` (identity). A float `0.0` is **not**
`False` (`0.0 is False` → `False`), so a bare numeric predicate can never trip the
lint. If `true`/`false` folded to Python `True`/`False` instead, `where false`
would spuriously fire W-WHERE-REST — flagging a literal the author wrote, which is
a different and weirder situation the reference intentionally does *not* flag.

**The genuinely quirky corner (documented, ported faithfully, do NOT "fix").**
Because literal-bools are numbers but comparison-bools are real bools, the folder's
type-mixing guard —

```python
if a is None or b is None or isinstance(a, bool) != isinstance(b, bool):
    return None
```

— treats `true` (the number `1.0`) and `(x < y)` (a real bool) as **different
types** and refuses to combine them. So `true == (x < y)` folds to `None`
(skipped), even though both are semantically "booleans." This is inconsequential
in practice: real `where` predicates are comparisons, and `None` just means "can't
statically decide, skip," which is always safe for a lint. It only *looks* wrong if
you assume `true`/`false` and comparison results are the same kind of value — they
are not, at the value layer.

**Rust port (must mirror both layers):**

- Value layer: `const_name_val` returns `true → 1.0` / `false → 0.0` (merged with
  the numeric `CONSTS`, which is fine — the sets are disjoint), and the folder's
  `FoldVal::Bool` is produced **only** by comparison ops. `sem::check_where_rest`
  fires only on `Some(FoldVal::Bool(false))`. See `rust/aitna-core/src/sem.rs`
  (`scalar_fold`).
- Type layer: `true`/`false` infer to sort `BOOL` (`"Bool"`) in `infer_name`.

**How this could bite us later:**

- Adding real boolean *values* (a runtime `Bool`, an `if`/`select`, logical
  `and`/`or`) would break the "the only bool is a comparison result" invariant that
  W-WHERE-REST (and any future fold-based lint) leans on. If you do that, revisit
  every `is False` / `FoldVal::Bool` check and the type-mixing guard together.
- Any new lint built on `_scalar_folder` / `scalar_fold` inherits this: do not
  assume a folded `true` is distinguishable from the number `1.0`, and do not
  assume a folded predicate that "is falsy" (`0.0`) is the same as one that folded
  to `False`. Only a real comparison-`False` should drive a "constraint violated"
  conclusion.
- The type-mixing guard means mixed bool/number sub-expressions fold to `None`
  (skipped), never to a wrong answer — keep that property when extending the
  folder's op table.
