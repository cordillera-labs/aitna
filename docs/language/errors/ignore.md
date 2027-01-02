---
title: Hide a message
summary: A comment that hides one message of the tools on one line, when the design is right as it is.
heads:
also: suppress warning, noqa, eslint-disable, pragma, false positive, disable lint, silence, aitna-ignore
---
# Hide a message

A warning can be wrong for your design. Here the rock goes into the ground on purpose, and the review calls that an
overlap. The comment `# aitna-ignore: CODE` on the line of the part hides that code for that part, and no other.

```aitna
let moss: Material = material(base_colour: (0.09, 0.16, 0.04), roughness: 0.95)
let granite: Material = material(base_colour: (0.3, 0.29, 0.28), roughness: 0.8)

half_buried = shape {
  part ground = cyl(0.3, 0.05) |> move((0, 0, -0.025))
  part rock = hull([sphere(0.07), sphere(0.05) |> move((0.09, 0.02, 0.03)), sphere(0.04) |> move((-0.04, 0.05, 0.08))])  # aitna-ignore: W-OVERLAP
  finish ground with: moss
  finish rock with: granite
}
```

![A grey rock, half buried in a round piece of green ground](../images/errors-ignore.webp)

## Three places

| the comment | what it covers |
|---|---|
| `# aitna-ignore: I-LET` at the end of a line | that line |
| `# aitna-ignore-next: I-LET` on its own line | the line below |
| `# aitna-ignore-file: I-LET` anywhere | the whole file |

Two codes: `# aitna-ignore: I-LET, I-ARRAY`. A reason can stand before it: `# the rock is half buried  # aitna-ignore: W-OVERLAP`.

## Rules

- **Repair first.** A message is hidden because the design is right, and not because it is in the way.
- **Put it on the line that the message names.** A message of the review names parts and no line. Then the line is that of
  `part NAME =`, of one of these parts.
- **An overlap is one message for each pair.** A comment on `rock` hides each pair with `rock` in it.
- **No comment hides an error** (`E-…`), a part that the build lost, or a rule that did not run.
- **`aitna check` and `aitna review` each answer for their own rules.** `check` says nothing about a comment for
  `W-OVERLAP`, because the review runs that rule.
- **A comment with no use is reported.** When the message is gone, the comment gives `W-IGNORE`. When the same message is on a line near it, `W-IGNORE` names
  that line. Remove it: later it can hide
  a new fault.

## Mistakes

```aitna wrong
let k = 0.1  # aitna-ignore                          # E-IGNORE: name the code, `# aitna-ignore: I-LET`
let k = 0.1  # aitna-ignore: I-LTE                   # W-IGNORE: no such code; the message offers `I-LET`
let k = 0.1  # aitna-ignore: E-NAME                  # W-IGNORE: an error cannot be hidden, so repair it
```
