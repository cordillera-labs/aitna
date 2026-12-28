# Agent-driven exploration: many ideas, live controls, proven bounds

**Status:** DRAFT, UNRATIFIED. The goal is Alex's, 2026-12-28. The order and the
design of step 1 are proposals.

## 1. The goal

> A real-time, agent-driven modeling exploration environment. Agents explore many
> ideas in parallel. They define interactive controls, so that the human can take
> part in the creative exploration and set the bounds of procedural generation.

One round of the loop:

1. The human states an idea.
2. Agents write several designs. Each design is one Aitna program: a family, not
   one model.
3. Each agent samples its own design, looks at the sheet, and repairs it.
4. The human sees one sheet for each idea, and opens any cell as a live model.
5. The human drags a control, locks a value, or marks a cell as good or bad.
6. Those choices become bounds and a new base for the next round.

A control is a `param` with a domain. A bound is a domain or a `where` rule. The
language needs no new construct for this loop.

## 2. The evidence: the NIGHT RUNNER sheets

The car of PR #54 has 22 parameters. An agent made it with this loop by hand:
random parameter values, a build of each one, one sheet of images, a look, a repair
of the program, and another round. The sheets showed defects that the default car
did not show. Alex named the sheets as the flow to build. Today that flow is a set
of scratch scripts, and no agent in the IDE can run it.

## 3. What exists

| Piece | State | Owner |
|---|---|---|
| Agent loop in the browser | BUILT: 12 tools. None sets a `param` or samples a design. | `2026-08-14-agent-connected-ide.md` |
| Sliders, locks, randomize, LOCK IN | BUILT, for the human only | `ide/src/variants.js` |
| Sampling and the meaning of a seed | stub, open questions Q1 to Q4 | `2026-08-18-parameter-space-sampling.md` |
| Checks on the built shape | stub | `2026-08-18-constraint-assertions-and-output-verification.md` |
| Branches, frontier, gallery | proposal | PR #51 |
| Direct three.js scene | work in progress | PR #52 |
| GPU evaluation | vision | the north star, PR #47 branch |

## 4. Order

1. **The sheet,** for agents and for the human (§5).
2. **Isolated workspaces and one shared history** (H0 and H1 of PR #51), so that
   several agents can work at the same time.
3. **The live gallery:** each idea has its sheet and its own controls.
4. **Evaluation speed** (§6): keep the link from a `param` to the parts it changes,
   and reuse each part that did not change.
5. **GPU materials, then GPU surfaces,** where a measurement shows the need.

Step 4 moves earlier if step 1 is too slow in use.

## 5. Step 1: the sheet

### 5.1 The agent tools

| Tool | Does |
|---|---|
| `set_params` | sets preview values, as the sliders do. It does not change the source. |
| `sample_sheet` | samples the design, builds each sample, and returns ONE image and one row of text for each cell |

`sample_sheet` takes:

- `count`: 1 to 16, default 9;
- `seed`: the same seed gives the same sheet;
- `mode`: `random`; `extremes` (one parameter at a time, at each end of its domain);
  or `near` (small changes around given values);
- `pin`: parameters that keep a given value. The locks of the human are always
  pinned, and an agent cannot release them.

Each cell shows its number. Each row gives the values that differ from the default,
and one of three results: built, refused by a `where` rule, or failed with its
diagnostic. A failed cell stays in the sheet as an empty cell with its reason. The
sheet never leaves it out.

### 5.2 What the human sees

The same sheet appears in the Variants tab. A click on a cell opens its values in
the live model. **Keep** and **Reject** mark a cell, and the agent receives the marks
with the parameter values. The agent can then propose a smaller domain. It never
changes a domain without a source edit that the human can see.

Marks last for the session only. A saved favourite belongs to the shared history of
PR #51, and this step must not make a second store.

### 5.3 The rule for an agent

Before an agent presents a design, it runs one `extremes` sheet and one `random`
sheet, and repairs or narrows what fails. This is a prompt rule. A sheet is a sample,
so it can find a bad region and cannot prove that none exists.

### 5.4 Done when

- An agent in the IDE makes the car's sheet from one request, with no script.
- The same seed gives the same parameter values in two browsers.
- A locked parameter has one value in every cell.
- A design with a forced failure shows that failure in its cell.
- The model and the source of the human do not change while a sheet builds.

## 6. The speed limit is program evaluation, not geometry

Measured 2026-12-28 on the car, one run each:

| Stage | Native | WebAssembly in Node |
|---|---|---|
| evaluate the program | 3.2 s | 5.2 s |
| build the mesh | 0.09 s | 0.14 s |
| bake the textures | 4.1 s | not measured |

The Node figure for evaluation includes the parse and the IR serialization.

- **Nine untextured cells of the car take about 48 s in one worker.** Three or four
  workers bring that to about 15 s. The median design of the corpus builds in
  0.2 s, so its sheet takes about 2 s. These three are estimates.
- **The GPU does not help the evaluation.** A debugger took 32 stack samples of the
  native compile. 31 were inside the `fn`s of the program, usually several calls
  deep. 19 were inside exact rational arithmetic (`gcd`, big-integer division).
  This is a small sample: read it as "most" and "about half".
- **So three different fixes apply,** in this order:
  1. *Make a call cheaper.* Reuse the result of a `fn` call with the same arguments,
     and reduce the cost of the exact numbers without a change to any value. This
     helps every edit, and the first build also.
  2. *Compute less.* `loft([a, b, c])` (PR #58) replaces most strip points with a few
     sections.
  3. *Do not repeat unchanged work.* This is incremental compilation, step 6 of the
     live-edit plan. It needs the link from a `param` to the values that read it.
- **Incremental compilation alone does not make every control fast.** A colour
  control changes little. `wheelbase` or `body_style` changes most of the car, so
  almost nothing can be reused.
- **The first task of step 1 is to measure fix 1:** how many `fn` calls repeat, and
  what the exact numbers cost.

Sheet cells use the untextured mesh first and add small textures when they are ready.

## 7. Open questions

| # | Question | Recommendation |
|---|---|---|
| **E1** | Is the order of §4 correct? | YES |
| **E2** | Seed to values: which rule? | One documented generator, keyed by parameter NAME, so that a new parameter does not change the others. |
| **E3** | Which view does a sheet use? | One view, chosen by the agent and equal in all cells. |
| **E4** | How do grouped controls and one control for many values work? | Use derived `let` values, as the car does with `aggression`. Add group names only when a design needs them. |

## 8. How this file retires

The goal of §1 goes to `DECISIONS.md` when it is ratified. Step 1 goes to
`completed/` when §5.4 passes. The other steps stay in the plans that own them.
