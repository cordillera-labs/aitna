# Lists that go to zero

Each row is a rule that the code breaks in some places today. The list of a rule names each place, with a reason. A new
place is an error, and so is an entry that is not needed any more, so a list only gets shorter. A test compares the count.
When a list is empty, delete its row; the rule stays. The user, 2026-12-31: "when we find something that we don't like,
we add a lint that flags it, and then have a burn down ratchet that explicitly lists exceptions to the lint".

| List | Entries | Rule | At zero |
|---|---|---|---|
| [`core_layers.txt`](tools/lints/core_layers.txt) | 38 | A module of `aitna-core` uses its own layer and those below, and no circle | each layer can be a crate, so a change builds less |
