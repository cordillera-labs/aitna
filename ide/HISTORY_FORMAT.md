# The history file (`.aitna-history`), format version 1

A history file holds one design with all its versions. This page is the contract. Each reader
and each writer of the file follows it. `src/history/file.js` is the implementation of the
editor, and `test/fixtures/history/` holds a file that a reader must accept and the cases
that it must refuse.

The file is one JSON object in UTF-8.

| Field | Type | Meaning |
|---|---|---|
| `format` | string | Always `"aitna-history"`. |
| `version` | integer | The version of this format: `1`. |
| `name` | string | The file name of the design, for example `"cup.aitna"`. |
| `current` | string | The `id` of the version that the author worked on last. |
| `texts` | object | Each text once: a key, and the full text. |
| `versions` | array | The versions. Each parent comes before its children. At least one. |
| `unfinished` | array | Texts with an error. A reader accepts a file without this field. |

## A version

| Field | Type | Meaning |
|---|---|---|
| `id` | string | Unique in the file. It has no other meaning. |
| `parents` | array of strings | Empty for a first version. The first parent is the version that was edited. |
| `source` | string | The key in `texts` of the program. |
| `files` | object | The name of each imported workspace file, and its key in `texts`. |
| `params` | object | The values that differ from the program: the name of a param, and a finite number or the text of an option (`knob`, `railgun(len: 2)`). |
| `at` | number | Milliseconds since 1970-01-01, UTC. |
| `by` | string | `"human"`, `"agent"` or `"sampler"` (random values). |
| `kind` | string | The action, for example `"type"`, `"slider"`, `"random"`, `"lock-in"`, `"agent"`. |
| `label` | string | What changed, in a few words. |
| `turn` | string | Optional. The versions that anybody made during one request to an agent have the same `turn`. It has no other meaning. |
| `checkpoint` | boolean | Optional. `false` when it is absent. See "Checkpoints". |
| `request` | string | Optional. The full request to the agent, on the checkpoint that the request made. |
| `star` | boolean | Optional. `false` when it is absent. |
| `name` | string | Optional. A name from the user, or the start of `request`. `""` when it is absent. |
| `archived` | boolean | Optional. `true` hides the version in a tree. |

`id`, `parents`, `source`, `files`, `params` and `at` are required. A reader shows an unknown
`by` or `kind` as it is.

An entry of `unfinished` has `id` (the version that the text came from), `source`, `files` and
`params`. A design has at most one entry for each version.

## Checkpoints

A version is a **checkpoint** when at least one of these is true: `checkpoint` is `true`, `star` is
`true`, `name` is not empty, or `parents` is empty. Every other version is a small edit. A reader
that shows a tree gives each checkpoint a card and puts the small edits between two checkpoints in
one row. A file with no `checkpoint` field therefore opens too.

`test/fixtures/history/tree.json` holds the cases of the tree, and `recorder.json` holds the cases
of the rule that makes the versions and the checkpoints.

## The rules

1. **All or nothing.** A reader refuses a damaged file as a whole and changes nothing.
2. **A version never changes.** A writer keeps the `id`, the content and the time of each
   version that it read. Only `star`, `name`,
   `archived`, `checkpoint` and `request` can change.
3. **Unknown fields stay.** A reader keeps each unknown field of the file and of a version,
   and a writer writes it back.
4. **A key of `texts` is local to the file.** A reader must not compute it or compare it with a
   key of another file. A writer can choose new keys.
5. **The version number** goes up when an old reader would misread the file. A new optional
   field does not change it. A reader refuses a number that is higher than its own.
6. **The file is data.** A reader runs nothing from it. The programs go through the checker, as
   any other text.
7. **An open file replaces nothing.** The editor gives the design a free name. It asks before it
   replaces an imported file that has another text.
