# Lints for the structure of the code, and lists that only shrink

**Status:** direction from the user (2026-12-31): "when we find something that we don't like, we add a lint that flags it, and then have a burn down
ratchet that explicitly lists exceptions to the lint". The design below is derived. Not built. The first part of it exists:
`rust/aitna-core/tests/module_edges.rs`.

## 1. What a number does not say

`module_edges.rs` holds one number, the size of the largest circle of modules. A number has two faults:

- It does not name the bad edges, so nobody can see what is left to do.
- A change can remove one edge and add another, and the number stays equal.

A list of the exceptions has neither fault.

## 2. The form

Each rule has a test, a message and a list. The lists are data files in one folder, `tools/lints/`, one file for each rule:

    # rule: a module uses only modules of its own layer or of a layer below
    link -> eval      # the linker reads the value of a param; goes away with core-values

1. **A new violation is an error.** The message says what the rule prevents and where the code belongs.
2. **An entry that has no violation any more is an error too.** So a repair removes its entry, and the list cannot hold old text.
3. **Each entry has a reason.** An entry that will stay says so. The others are work to do.
4. **A new entry needs a reason in the pull request.** The list is in the diff, so a reviewer sees it.
5. **What the rule cannot read, it reports.** It does not pass in silence.
6. **A rule guides an author who cooperates.** It matches the forms that people write, and no hidden ones. A test holds that border.
7. **Each rule has a test that fails** when the check in it is taken out.

`BURNDOWN.md` in the root has one row for each list that must go to zero: the rule, the count, and what happens at zero. A row that is at zero is
deleted. The counts come from the lists, and a test compares them.

## 3. The first rules

| Rule | Why | Start |
|---|---|---|
| Layers of `aitna-core` | the circle of 42 modules | each edge that goes up a layer is one entry; the number stays until the list takes its place |
| Layers of the Python package | `aitna/` must not import `aitna/bpy/`; `import_guard` holds a part of this | read what `import_guard` holds, and extend that |
| `ide/shared/` imports nothing of the editor or of the site | the viewer has its own bundle | probably zero entries |
| An error that is dropped with no message | a silent ignore is the worst defect of this project | measure first: a rule with many false reports is not worth it |
| Each test file runs in some job | nine tests ran in no job (2026-12-31) | the test of the models does this for its own folder |

A rule comes from a defect that happened. Do not add a rule for a taste.

## 4. The order

1. The list for the layers of `aitna-core`, with the next step of the module cleanup. 2. `BURNDOWN.md`. 3. The other rules, one small pull
request each. The repair of an entry goes to the branch that already changes that file.
