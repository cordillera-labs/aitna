# Lists that go to zero

Each row is a rule that the code breaks in some places today. The list of a rule names each place, with a reason. A new
place is an error, and so is an entry that is not needed any more, so a list only gets shorter. A test compares the count.
When a list is empty, delete its row; the rule stays. So a thing that
we do not want gets a lint that names it, and a list of the present exceptions.

| List | Entries | Rule | At zero |
|---|---|---|---|
| [`core_layers.txt`](tools/lints/core_layers.txt) | 20 | A module of `aitna-core` uses its own layer and those below, and no circle | each layer can be a crate, so a change builds less |
