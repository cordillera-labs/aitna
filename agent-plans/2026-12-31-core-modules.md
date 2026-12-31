# The modules of `aitna-core`: cut the cycle, then split

**Status:** RULED by the user (2026-12-31): do it now, in small pieces that can go together, and not after the queue of pull requests. "Small contained
extractions, that will be easier to reconcile with in-progress work that's landing." The split into crates (step 3) waits for its own word. Not built.

## Why

A test runs again when a file that it can read changed. The Rust tests see one crate, `aitna-core`, with about 132,500 lines in 90 modules.
45 of the last 60 merges changed that crate, so a store of results for each crate gives little today. Two sessions that work in the same
file also conflict at each merge.

## What the code has now (main at eb2562b6)

Measured from the `crate::` paths, with comments, texts and test modules left out. The measure reads text, so step 0 checks each edge.

- 375 edges between modules. Most modules have edges in one direction only.
- **One cycle of 39 modules with 86,455 lines:** `sem`, `compile`, `eval`, `realize`, `anim`, `seat`, `chart`, `csg` and 31 smaller ones.
- Three cycles of two modules: `texbake` and `atlas`, `finish` and `decal`, `review` and `pieces`.
- **12 edges hold the large cycle together.** Without them the largest cycle has about 25,500 lines. The order is the one of a greedy search.

| edge | references | largest cycle after it |
|---|---|---|
| `exactnum` → `link` | 1 | 76,846 |
| `realize` → `csg` | 2 | 74,313 |
| `loft` → `sem` | 1 | 59,711 |
| `relief` → `compile` | 1 | 57,228 |
| `fn_defaults` → `rewrite` | 1 | 56,441 |
| `ir` → `anim` | 3 | 55,665 |
| `sem` → `texdecode` | 1 | 54,917 |
| `anim` → `part_motion` | 1 | 54,245 |
| `compile` → `instance_records` | 2 | 53,813 |
| `picks` → `ide` | 3 | 53,581 |
| `picks` → `compile` | 2 | 28,124 |
| `eval` → `link` | 1 | 25,457 |

`references` counts the `use` lines and full paths, and not each call. Some edges are one small function in the wrong module: `loft`
takes `ordinal` from `sem`, and `relief` takes `neumaier_sum` from `compile`. Others can be real, for example `eval` → `link`.

- **`sem.rs` has 21,290 lines.** `impl Sem` alone has about 12,000, and the tests about 4,400.

## The rule for each step

No behavior changes. Each step moves code and changes paths, and nothing else. All gates stay green with no new golden, and the CLI gives
the same bytes for the corpus. One step is one pull request.

## The steps

0. **Check the 12 edges.** For each one: a helper in the wrong module (move it), a type in the wrong module (move it), or a true
   recursion (say so, and leave it).
1. **Move the easy ones.** A test then reads the edges and fails when a module of the lower group uses one of the upper group. So the
   cycle cannot come back.
2. **Split `sem.rs`** into a folder `sem/`: the tests; the bridge to the shape of the Python tree; the vocabulary of heads; the
   taint analysis; the analysis of `animate`; the suggestions of structure; the exact `where` fold. Then `impl Sem` by the
   statement that a function checks. The Python twin `checker.py` keeps its layout.
3. **Split the crate,** when the measure below says that it pays. A first cut, to be checked against the edges: the parser and the
   checker; geometry; textures; animation and review. `aitna-core` stays as the crate that exports all of it, so the CLI and the wasm crate do not change.

## What must be measured before step 3

- The time of each Rust test binary, building apart from running. Reuse of results helps the running only.
- For the last 60 merges: the share of that time that the split would save.
- The size and the speed of the wasm bundles after the split. Code in another crate can lose an inlined call.

## How it lives with open branches

- An item that moves leaves a `pub(crate) use` in its old module, so an open branch compiles with no change.
- A pull request moves only what one edge or one extraction needs. It renames nothing and formats no other line.
- Before an extraction, look at which open branches touch those lines. The parts that no branch touches go first.
- The test of step 1 is a ratchet: the largest cycle can get smaller and not larger.
