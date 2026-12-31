# The modules of `aitna-core`: cut the cycle, then split

**Status:** RULED by the user (2026-12-31): do it now, in small pieces that can go together, and not after the queue of pull requests. "Small contained
extractions, that will be easier to reconcile with in-progress work that's landing." The split into crates (step 3) waits for its own word. Not built.

## Why

A test runs again when a file that it can read changed. The Rust tests see one crate, `aitna-core`, with about 132,500 lines in 90 modules.
45 of the last 54 merges that started the gates changed that crate, and 33 of the 45 changed the last layer (compile, eval, review,
animation), which each long test needs. So a split saves few test runs. The reason for this plan is the order in the code: two sessions that work in the same
file also conflict at each merge.

## What the code has now (main at a3a51c1c)

Measured by the reader of the ratchet test: `use` trees and full paths, with comments, texts and `#[cfg(test)]` items left out. An earlier count
on this page (39 modules, 12 edges) came from a text search that missed edges.

- **One cycle holds 60 of the 90 modules.**
- `exactnum` → `link` alone holds the geometry in it: without that edge it has 49. `link.rs` is two things, the tape that a number writes on and
  the linker, so the tape becomes a module of its own.
- 11 helpers sit in the wrong module, for example `ordinal` in `sem` and `neumaier_sum` in `compile`.

| step | largest cycle after it |
|---|---|
| the 11 helpers move down (`refactor/core-edges`) | 56 |
| `tape.rs` (`refactor/core-tape`) | 42 |
| 19 more edges with 27 paths, by a greedy search; seven of them are the type `Mesh` in `realize` | 7 |

The 19 edges are not checked yet for a true recursion.

- **`sem.rs` has 21,290 lines.** `impl Sem` alone has about 12,000, and the tests about 4,400.

## The rule for each step

No behavior changes. Each step moves code and changes paths, and nothing else. All gates stay green with no new golden, and the CLI gives
the same bytes for the corpus. One step is one pull request.

## The steps

0. **Check each edge.** A helper in the wrong module (move it), a type in the wrong module (move it), or a true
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
