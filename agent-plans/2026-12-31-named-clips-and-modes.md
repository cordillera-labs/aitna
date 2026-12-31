# Named clips and modes: which movements belong together

**Status:** direction RULED 2026-12-31, the spellings `clip NAME = { … }` and `poses NAME = [ … ]` RULED (section 8). Ruled by the user: the eval tests blocks (B) against lists (A),
and the user likes the look of blocks; `loop` motions play under each `once` clip in the review; `I-REACH` is one line with
a count, and the list comes on request; the editor AND the viewer get a selector of the animations (section 4.1).
Nothing is built.

The direction, in the words of the user: "A flexible humanoid has dof such that they could clip through themselves if
that were physically possible but that doesn't make those dof unphysical."

## 1. The problem

The range of a joint says how far THAT joint goes. The review reads the ranges as a promise about all joints
together. For a crane this is correct. For a body with two arms it is not: each arm can reach the place of the other,
and no fault follows from it.

Measured on `main` 97ca13c17 with two arms that can each swing in front of a body:

```aitna
joint swing_left = hinge left to: (axis(segment((-0.08, 0.08, 0.3), (-0.08, 0.08, 0.2)))) -> a: angle in 0..2.4 rest: 0
joint swing_right = hinge right to: (axis(segment((0.08, 0.08, 0.2), (0.08, 0.08, 0.3)))) -> b: angle in 0..2.4 rest: 0
animate swing_left once period: 2
animate swing_right once period: 2
```

| tool | what it does today | result |
|---|---|---|
| `review --tier=animation` | plays all channels at one time | `W-CLASH` at `swing_left≈2.20, swing_right≈2.20` |
| `review --tier=mechanism` | moves each axis alone to its two ends, then reads 16 points in the box of ALL axes | the same `W-CLASH` |
| `export glb` | writes one clip `once` with both arms (all that repeats goes to one clip `loop`) | an engine can not play one arm alone |

The text of the warning says "a real mechanism never sweeps one part through another". For this model that is false.

Three effects follow.

1. **The author writes interlocks for the tool.** The author of a large machine with several clips reported this: the
   formulas hold factors that switch off the other clips and the sliders while one clip plays. The motion does not need them.
2. **The program can not say what its clips are.** `--clip lap=pace` is an option of one command. The review, the
   editor and the viewer do not see it.
3. **A sample in the box of all axes says little.** 16 points in a box with 20 axes leave most pairs of
   joints untested. 16 points in a mode with three axes are a real test.

A defect found on the way: two `animate` lines for one joint, `once period: 2` and then `over 2.4..0 once period: 1`,
pass `check`, and the export drops the first with no message (AF-478). With clips the two lines are legal, one in each
clip. In one clip they become an error.

## 2. What it means

`Q` is the set of all values of the free axes: the params with a range that drive a joint or a size, and the
joints with a free DOF (`review/clash.rs::domain_box`). `q₀` is the rest value of each axis.

- A **clip** `c` is a path `γ_c : [0, T_c] → Q`. An axis that the clip does not name stays at `q₀`.
- A **mode** `M` is a set of axes with a range for each. It states a box `B_M`: the axes of `M` take each value of their
  ranges in each combination, and the others stay at `q₀`.

The review then asks for no clash on the set

```text
R = ⋃ γ_c  ∪  ⋃ B_M  ∪  ⋃ᵢ Lᵢ      Lᵢ = axis i over its range, the others at q₀
```

A pose outside `R` is POSSIBLE and nobody PROMISED it. The two words are the whole idea.

| where two parts meet | today | proposal |
|---|---|---|
| in a clip | `W-CLASH` | `W-CLASH`, and it names the clip |
| in a mode | `W-CLASH` | `W-CLASH`, and it names the mode |
| one axis alone, and no set names it | `W-CLASH` | `W-CLASH` |
| only in a combination that no mode states | `W-CLASH` | `I-REACH`: "`left` can reach `right` when `swing_left` and `swing_right` are both above 1.9" |

**A model with no mode keeps the test of today:** the box of all axes, with `W-CLASH`. The report adds one line: "no
mode is declared, so each combination was tested". So a simple mechanism loses nothing, and no fault gets quieter by
an omission.

**An axis alone stays a warning when no set names it** (ruled, section 8). A knee that goes through its own thigh has a wrong
range, and the set of the knee finds it. So `Lᵢ` in `R` runs over the axes that stand in no set.

`I-REACH` needs the poses of the full box. The sweep of today gives them; only the grade changes.

## 3. The spellings

`clip`, `mode` and `motion` are no names of anything in the 383 programs of the corpus. `clip x = …` and `mode x = …`
are parse errors today. Each example says the same: two clips and one mode.

### A. Lists: name the channels that go together

```text
animate swing_left once period: 2
animate swing_right once period: 2
animate breath loop period: 4

clip wave = [swing_left, breath]
clip point = [swing_right, breath]
mode carry = [waist, swing_left over 0..1.2, swing_right over 0..1.2]
```

- Short, and it is the list that `finish [a, b]` and `break [a, b]` have. An older eval of names already gave
  `clip walk: gait, bob` (DECISIONS, "Naming decisions on the language surface").
- One joint has one `animate`. An entry can replace its range, `clip close = [door over 1.6..0]`, so a door can open in one
  clip and close in another. The clips share the period and the curve: "close the jaws, THEN lift" and "lower, THEN open"
  need two curves for each joint, and a list has no place for them.

### B. Blocks: the motion stands inside its clip

```text
clip wave = {
  animate swing_left once period: 2
  animate breath loop period: 4
}
clip point = {
  animate swing_right once period: 2
  animate breath loop period: 4
}
mode carry = [waist, swing_left over 0..1.2, swing_right over 0..1.2]
```

- One joint can move in two ways in two clips. This is what a door, a gripper and a walk cycle need.
- What a clip does is in one place. A motion that two clips share stands there two times.
- An `animate` outside each block keeps its meaning of today.

### C. A label on each `animate`, and a `where` for the mode

```text
animate swing_left once period: 2 clip: wave
animate swing_right once period: 2 clip: point
animate breath loop period: 4 clip: [wave, point]
where clear(waist, swing_left, swing_right)
```

- The smallest change: one more argument, and one more predicate for `where`.
- A clip has no line of its own, so a wrong name makes a new clip with no message. The mode has no name, so the
  viewer and a report can not name it.

**Recommendation: B for clips, and the list for modes.** B is the only one in which a joint can have its own timing in
each clip. A is the second choice.

### A value that a mode holds

A tool comes out of a forearm only when the arm is raised. A mode can hold an axis at a value:

```text
mode work = [tool_out, waist, arm_raise = 1]
```

`= 1` holds the axis, `over a..b` gives a smaller range, and a name alone takes the full range. With this the review tests
the tool with the arm raised, and the program needs no interlock in its formulas. A clip block can take the same line.

## 4. What each tool does with it

- **`export glb`** writes each clip with its name. `--clip` on the command line still works and wins over the program.
  With no clip in the program, the file is as today: `loop` and `once`.
- **`review --tier=animation`** plays the clips of the file, one after the other with the `loop` channels under each `once` clip, as an engine plays them. The review and the export must read ONE
  list, or they part again.
- **`review --tier=mechanism`** reads `R` of section 2.
- **`--only=NAME`** reviews one clip or one mode: fast work on one movement of a large model.
- **The viewer and the editor** have a selector of the animations (section 4.1), and a group of sliders for each mode.
- **The GLB** carries the modes in `extras`, so a game or a controller can read which movements are safe together.
- **A shape inside another shape** brings its clips and modes. The host names them through the instance:
  `mode reach = [waist, gripper.work]`. The channels of an instance that no clip of the host names behave as today.

### 4.1 The selector of the animations

The editor and the viewer let the user choose which animation plays. Today the viewer plays each channel together, and a
`once` channel starts again at the end of each period (`stage.js` takes the time modulo the period), so a hatch jumps shut.

- **The entries:** the clips by name, then `All loops` when the shape has loops outside its clips, then `Rest`. A shape with
  one entry shows no selector. A shape with no `clip` gets the two entries that its file has, `loop` and `once`.
- **A `once` clip** plays one time and holds its last pose. A button plays it again.
- **One place for the choice.** It is a part of the view state, not of the program. A new build, a changed slider and a
  switch to another variant keep it, by the NAME of the clip. If the other variant has no clip with that name, the view
  shows its first entry.
- **Variants.** One selector stands above the grid, and each cell plays the clip with that name, all on one clock. So the
  user compares the same motion in each design. A cell without that clip stands at rest, and its label says so.
- **A share link and `<aitna-view>`** can name the clip: `clip="wave"`. A page can so show one motion.
- **The export panel** lists the clips, each with a check mark. Its film and picture tools take the chosen clip.
- **A mode** is an entry of its own group, "Move by hand": it shows the sliders of the mode, holds the held axes, and stops
  the clip.

The selector reads the clip list of the compiled model. The editor, the viewer, the review and the export must take it from
one function in `aitna-core`.

## 5. What this does not say

- **An engine can blend two clips.** The pose between them is in no clip and in no mode. A mode that holds the axes of
  both covers it.
- **Order and conditions** ("first the arm, then the tool") are the state of a game. Operational semantics §9.1
  keeps state out of the language. A mode states a set of poses and no order.
- **A clean result is a sample.** A thin part can pass another between two poses (DEFERRED, "Continuous-time animation
  interference").

## 6. The eval, before any code

Haiku and Sonnet, cold, one shot, as for `break` and named choices.

1. **Guess** (no description of the feature): "this robot has a wave clip and a point clip; its arms may cross". Count which
   spelling and which word come.
2. **Use** (one page of docs for A and one for B): a gripper that opens and closes, a machine with two arms, a crane.
   Measure: does it parse, are the clips correct, does the author see that a crane needs no mode.
3. **Repair**: give an author an `I-REACH` and a `W-CLASH`, and see whether the first makes them cut a correct range.

The words are part of the test: `mode` against `motion` and `range`, because `loop` and `once` are also called modes in
the spec.

### 6.1 Results (round r59, 2026-12-31)

Two Haiku or Sonnet authors for each cell, cold, one shot, no checker. The feature is not built, so each clip was
rewritten to the syntax of today and given to `check`. Nobody played the clips.

**The harness gave a hint to 14 authors.** It copies the last message of the user into each subagent, and that message
said "test blocks against lists. I personally like the look of blocks". The four "guess" results of those authors do not
count. The ten "use" results have the same hint in both arms. Four new "guess" authors ran as separate cloud sessions
that saw only the task.

Use (the docs name one spelling):

| | blocks (B) | lists (A) |
|---|---|---|
| gripper: "close, then lift" and the reverse | 2 of 2 | 2 of 2, one with a workaround |
| robot with two arms: the two clips and the two modes | 2 of 2 | 2 of 2 |
| crane: no mode is needed, none written | 2 of 2 | not tested |

- Each program parses after the rewrite, and each clip passes `check`.
- With a list, a joint has one `ease:` for all clips. The Sonnet author added two params and the inverse formulas to give
  `grab` and `drop` their own order. In a block each clip has its own `ease: stops(…)`.

Guess (the clean authors, no description of the feature):

| author | a clip | a set of joints that move freely |
|---|---|---|
| Sonnet, gripper | `clip grab { animate … }` | not asked |
| Haiku, gripper | `clip grab = sequence { animate … }` | not asked |
| Haiku, robot | `clip wave { animate … }` | `motion left_work = [waist, left_shoulder, left_elbow]` |
| Sonnet, robot | `animate … clip: wave` | `motion left_arm_work = [waist, left_shoulder, left_elbow]` |

- Three of four wrote a block, one a label (C), none a list. All four chose the word `clip`.
- Both robot authors wrote the list for the mode, with the entries of section 3 and with the word `motion`.
- Two blocks of three have no `=`.

Found on the way, for each spelling: no construct says "A, then B" inside a clip; the blink of a material does not reach
the GLB (AF-66), so two authors moved the lamp instead; the docs must say that joints outside a clip stay at rest.

Step 3 of the eval (repair) did not run. It needs the messages, so it runs with step 3 of section 7.

### 6.2 The set of joints, with the word `joint_group` (round r60, 2026-12-31)

Five separate cloud sessions, cold, one shot, with one page of docs in the prompt. Nothing was checked or played.

| author | brief | result |
|---|---|---|
| Sonnet, Haiku | robot with two arms, two ways of use | the right joints 2 of 2. Haiku cut the waist to ±0.4 in both sets, and the brief says that it moves freely |
| Sonnet, Haiku | workshop arm: one way with the blade in, one with the boom held upright and a quarter turn | 2 of 2, with `boom_lift = 0.25◌` and `base_turn over 0..0.25◌` |
| Haiku | crane, all joints together | no set written, which is right |

**A fault of the design.** Both authors of the workshop arm saw that section 2 tests each joint alone, with the others at
rest. The blade alone, with the boom level at rest, hits the rack. The brief calls that normal, and no set can say so.
Sonnet changed the rest pose of the model to pass the review. Proposal: a joint that stands in a set is tested in its
sets and in the clips, and not alone. A joint that no set names is tested alone. The knee through its own thigh is still
found, because its set takes its full range.

The docs must say: `clip` and the set stand in the shape body; an entry is the name of a joint or a param; a held value
can be an expression; `pingpong` is legal in a clip; what a rest pose does to the test.

**The word `poses` (round r61, 2026-12-31).** Three new cloud sessions, the same method, the robot (Haiku) and the
workshop arm (Haiku, Sonnet). Each program has the right sets, 3 of 3: the waist keeps its full range, the boom is held
with `lift = tau/4` or `lift = 0.25◌`, and the blade is held or left out. Nobody read an entry as one pose, and nobody
changed the rest pose. Nothing was checked or played. Two authors ask the docs for an example with an angle or an
expression in an entry, and one asks whether an entry takes the name of the joint or of its degree of freedom.

## 7. The steps

| step | content | needs |
|---|---|---|
| 0 | AF-478: a second `animate` of one joint is an error, in both kernels | nothing |
| 1 | the eval: guess and use DONE (6.1) | nothing |
| 2 | `clip` in both parsers, both checkers, the IR and the export; the animation tier plays each clip with the loops outside the clips | nothing |
| 3 | `poses`, `I-REACH`, `--only` in both kernels | step 2 |
| 4 | the selector in the viewer, the editor, its variants, the share link and the export panel, with a `once` clip that holds | step 2 |
| 2b | `sequence` (section 10) | step 2 |
| 5 | slider groups for the modes; `extras` in the GLB; docs | step 3 |

## 8. Open questions for the user

1. RULED 2026-12-31: a clip is a block, `clip NAME = { animate … }`. `clip NAME {` is an error whose text gives the repair.
2. RULED 2026-12-31: the keyword is `rangeset`: `rangeset NAME = [ … ]`. It names a set of ranges that the machine may use together: each
   entry gives the range of one joint or param, and `= v` is a range of one value. It takes the place of `poses`, which was ruled earlier on
   the same day and never landed. The user: "the name pose implies a static fixed position, whereas our poses are really more like sets,
   parameter sets that are meant to move together." Also looked at: `mode`, `joint_group`, `motion`, `moveset`. No new eval round. Where this
   plan says "mode" or `poses`, read `rangeset`.
3. RULED 2026-12-31: an axis that stands in a `poses` set is tested in its sets and in the clips, and not alone (6.2). An
   axis that no set names is tested alone.
4. RULED 2026-12-31, four choices of the build of `clip`: a joint that a clip does not name stays at rest; a clip with a
   `once` line plays one time and its loops run until it ends; one joint in a clip and outside the clips is an error; the
   clip of an instance is `INSTANCE__CLIP`, and copies play together.

## 9. What the repository already had

- **DEFERRED, "`clip` language construct"**: four cold probes were unanimous on `clip walk: gait, bob`, a list of channels.
  That entry parks the construct and holds the spelling. The ruling of section 8 replaces it: a list gives one joint one
  timing in all clips (6.1). The build of step 2 closes the entry and moves the reason to DECISIONS.
- **DECISIONS, "Animation export: N keys always"** (2026-08-06): each named clip has a rest-hold on every joint that it does
  not drive. The first choice of item 4 is the same rule.
- **RESEARCH, "Blender's exporter DROPS the rest-hold"**: the Rust writer keeps it on purpose, and a repeated `--clip NAME`
  joins its channels.
- **TECH_DEBT, "A named clip's KEY LAYOUT is not graded"** and "No gate reads DEFAULT_PERIOD": a clip in the source makes
  both larger. Step 2 says which part it closes.
- Nothing older exists for a set of joints that move together (`poses`).

## 10. `sequence`: clips one after the other

**Status:** RULED by the user, 2026-12-31: the word `sequence`, and the rule of the starting value. Not built.

```
clip close    = { animate jaws over 0..1 once period: 0.5 }
clip lift     = { animate arm over 0..1.2 once period: 1 }
sequence grab = [close, lift]
```

`clip` is a block of motions that play together. `sequence` is an ordered list of clips, and a clip can stand in it two
times. `poses` is a list of axes with no order. An export writes a sequence as one animation, as it writes a clip.

**Meaning.** A clip `c` has a length `T(c)` and gives a value to each joint that it names, for each time in `0..T(c)`. In
`[c₁, …, cₙ]`, the clip `cᵢ` starts at `T(c₁) + … + T(cᵢ₋₁)`. For a joint `j`, take the clips of the list that name `j`:

- inside such a clip, `j` has the value that the clip gives;
- after such a clip and before the next one, `j` holds the end value of that clip;
- before the first such clip, `j` has the first value of that clip (**the rule of the starting value**);
- if no clip of the list names `j`, it has its rest value.

So the pose at `t` is a function of `t` and of the program. No clip reads the end pose of another clip.

1. **Ranges are absolute.** `lift` means `arm` from 0 to 1.2 in each list. No clip says "from the value of now".
2. **Why the starting value.** A landing gear that retracts: the door opens, then the leg swings in. With the rest value
   before the first move, the leg is folded while the door opens and then jumps out. It must stand out from the start.
3. **A jump is found with no play.** When a clip starts a joint at another value than the one it holds, the checker names
   the joint, both clips and both values. Open: an error or a warning.
4. **Only a clip that ends can stand in a list.** A clip with no `once` line has no end, so it is an error there.
5. A `loop` outside all clips runs under a sequence on its own clock, as under each clip.
6. The animation review plays each sequence as it plays a clip.

7. **A step can have no name** (RULED by the user, 2026-12-31). A block `{ animate … }` can stand in the list in place of the
   name of a clip, and one list can hold both. The block has the meaning of a clip. It exists only in its sequence: no
   export writes it as an animation, and no selector shows it. **A named clip is always exported**, also when a sequence uses it.

```
sequence extend = [
  { animate door over 0..1 once period: 1 },
  { animate leg over 0..1 once period: 2 },
]
```

**Open.** A sequence in a sequence (a cycle is an error if it is legal). Two clips that overlap ("lift starts before the jaws are shut")
have no spelling, and none is planned until a model needs it.

### 10.1 Results (round r62, 2026-12-31)

Ten authors in clean sessions (Haiku and Sonnet), with one question for each. Four read a program, and six wrote a landing gear with
`extend` and `retract`. Nobody ran the checker, and the programs were read, not played.

| Question | Result |
|---|---|
| Read `clip grab = [close, lift]` (2) | Both read "one after the other", with the right values. Both named "at once" as the other reading; one was 70 % sure. |
| Read `sequence grab = [close, lift]` (2) | Both read it right, and neither named "at once". |
| Write with a clip list (2) | One wrote the lists. The other wrote no list and held the values with `ease: stops(…)`. |
| Write with `sequence`, **with no rule for the start** (2) | One wrote the lists and expected a report of a jump in `retract`. The other wrote no sequence, for the same reason: "nothing says how to hold one elsewhere". |
| Guess a spelling (2) | Both wrote a line `then` between the `animate` lines of one clip. |

1. **The word helps.** `sequence` removes the reading "at once".
2. **The rule of the starting value is necessary in the docs.** The docs of the round did not have it. Three of the four authors
   with a list stopped at the same point: how does `retract` begin with the leg out? The rule gives the answer, and the page
   must show `retract` as its example.
3. **The docs must also say:** a clip and a sequence stand in the body of the shape; a range can go down (`over 1.2..0` with
   `once`); `over` can be absent, and the motion then takes the full range; the rule "a joint that a clip does not name is at
   rest" is for a clip that plays alone.
4. **`then` between lines was the guess of both free authors.** The ruling is `sequence`. `then(e1, e2)` is an ease
   already, so a second `then` has two meanings. Blocks with no name in a sequence are nearest to that guess (RULED, point 7 of section 10).
