# Agents that work in parallel, each on a branch of its own

**Status:** IN WORK on `local/parallel-agents`, 2026-12-30. The goal is the user's: many ideas at one time,
and a person who walks from one to the next and moves its sliders. Slices 1 and 2 of
§6 are BUILT. Slices 3 and 4 wait until the user sees slice 2. The design is UNRATIFIED.

**How this file retires:** the rules of §2 and §3 go to `DECISIONS.md` when the user accepts them. The file then
moves to `completed/`.

## 1. What a person gets

A person writes one request and picks 2 to 4 ideas, or starts a second request while the first one runs. Each
agent works on its own branch of the history. The design of the person changes only when they choose "Continue
from here". The tree shows the branches in work, and a second view shows the ideas side by side as live models.

## 2. What a SESSION is

A session is one agent, one request and one branch. `ide/src/agent/session.js` holds it. The module imports no
state of the page: `main.js` gives it everything through one object, so the present design cannot leak into it.

| A session owns | What it is |
|---|---|
| its text | the program, the imported files and the preview values: a COPY of the version it started from |
| its revision | a `createRevisions()` of its own; a write names the revision, as in the editor |
| its undo | its versions. No edit of an agent enters the undo list of the editor, and Ctrl+Z of the person changes no text of an agent |
| its cancel | one `AbortController`. It stops the model call, the compile that runs, and each one that waits |
| its host | the object behind the tools (`tools.js`): the same contract as the host of the editor |
| its pose | the phases and the joint values that it set, for its own screenshots |
| its cost | the requests and the tokens of its model |

The sessions SHARE three things, and none of them holds a design:

- **The compile pool** (`ide/src/agent/pool.js`), §3.
- **One picture worker.** It draws one model at a time and keeps none.
- **The history.** `history.record(handle, state, act, { parent, move: false })` puts a version under the last
  version of the session and leaves the current version of the person alone.

Rules that follow:

- A session keeps the handle of the design that it started in. The person can open another design, and the versions
  still go to the right one. `history.hold` keeps one handle for one design while a session runs.
- A program with an error makes no version. When a session ends with such a text, the text stays beside its last
  good version ("unfinished text").
- The locks of the person on parameters hold in the session, as they were at its start.
- The review runs at the level that the person had at the start.

## 3. The pool

- **The size** is half of the cores, from 1 to 3. The sessions, the variation sheet and the pictures of the
  history take their workers from the one pool. The live design keeps its own workers.
- **One module.** The page compiles the wasm file once, and each worker of the pool gets the compiled module.
- **A LEASE** is one worker for one sequence of calls: a build session needs all its calls in one worker. The leases
  are given in the order of the requests, so no session starves.
- **The person first.** Before each call of an agent the pool waits while a build of the person runs, or while a
  hand types or drags. A call that already runs goes to its end, because a wasm call has no pause. The wait has
  a limit of 4 s, so a person who types for minutes does not stop the agents.
- **A cancel** ends the worker when a call runs in it. The next lease starts another one.
- An idle pool ends its workers after 10 s.

## 4. The end of a session

| The end | The tree |
|---|---|
| the agent is ready | its last version is a checkpoint with the text of the request as its name |
| an error, or a limit | the same, and the card says the reason |
| the person stops it | the same, and the card says "stopped" |
| no version | a card with the reason stays below the start until the person closes it |

The reason is in this tab only. After a reload the checkpoint is a normal checkpoint. A reload during the work ends
the session. The versions that it made stay as small edits.

## 5. The card of a branch in work

The pure layout (`tree.js`) gets one more item below the last version of the session. It has the last picture
that built, a line for what the agent does now, and a stop button. It is no version, so nothing of it is stored.

## 6. The slices

1. **The session and the pool**, with tests: two agents that write at the same time, one that fails, one that is
   cancelled, and a person who edits in between. BUILT.
2. **The card in the tree.** BUILT. A test starts the agents: the page has no control for it yet.
3. **The start**: the number of ideas, and a second request while the first one runs. Each agent gets one line about
   what the others try. The page shows requests and tokens for each idea.
4. **The ideas side by side**, as live models with sliders. BUILT for 2 to 4 versions, with one clock for the clips
   (`ide/src/view/live-views.js`, in the dialog of `ide/src/history/compare.js`). §7 has the measurement of the
   choice, and of the result.

## 7. How many live models the browser holds (MEASURED 2026-12-30, for slice 4)

A throw-away page with the compiler, the snapshots and the shaders of the IDE. Each view is 360 × 270 with a shadow
map of its own, and all the cameras turn. The iris hatch has 38 parts, 76 draw calls and 36,000 triangles with
the shadow pass. The machine has 4 cores, NO graphics processor (the browser draws on the cores) and other work on it.
So the frame times are an upper limit, and only their ratios count. The time of the page thread, the
memory and the number of contexts do not depend on the missing processor in that way.

| Iris hatch | 4 views | 8 | 16 | 17 | 32 |
|---|---|---|---|---|---|
| one canvas: all pictures there | 1.2 s | 1.3 s | 1.7 s | 1.9 s | 2.5 s |
| one canvas: frame, all views / one view | 131 / 33 ms | 263 / 35 ms | 536 / 39 ms | 585 / 43 ms | 1107 / 44 ms |
| one canvas: page thread for all views | 3 ms | 6 ms | 13 ms | 13 ms | 26 ms |
| one canvas: memory of the page + the graphics process, equal parts shared | 111 MB | 170 MB | 271 MB | 308 MB | 520 MB |
| the same, nothing shared | 130 MB | 217 MB | 383 MB | 420 MB | 722 MB |
| a canvas for each view: all pictures there | 4.2 s | 9.6 s | 16.5 s | 17.4 s | 33.8 s |
| a canvas for each view: memory | 153 MB | 270 MB | 500 MB | one view lost | 16 views lost |

A stool of 2 parts and 796 triangles: 44 ms for 4 views, 173 ms for 16 and 683 ms for 64 on one canvas. With a
canvas for each view, 16 views need 6.7 s, and each view after the sixteenth loses the oldest one too.

- **The contexts are the hard limit of several canvases.** The browser holds 16 for the page, and the next one kills the
  OLDEST. In the IDE that is the viewport of the person. Each context also compiles all the shaders again: about 1 s
  for one more hatch.
- **One canvas has no such limit up to 32 hatches or 64 stools.** The time for a frame limits it, and it grows with the
  views that move. A view that does not move costs nothing, when only the views that changed are drawn.
- **The compile workers do not limit the views.** A worker with a hatch built holds about 31 MB, after 70 MB for the
  first one. A view needs no worker, only a change of a slider does: 0.28 to 0.34 s for the hatch and 9 to 16 ms
  for the stool, one build at a time.

RECOMMENDED for slice 4: one canvas behind all the cards, a scissor rectangle for each view, equal parts shared by
their key, and a draw only for a view that changed. A copy from one hidden canvas into a 2-D canvas for each card
costs the same and is the way out if the scroll of the page and the one canvas do not stay together. The 2 to 4 ideas
of one request are then all live. Not measured: a real graphics processor, a phone, and other browsers.

**The built dialog, measured on the same machine** (MEASURED 2026-12-30). The versions are iris hatches with other values
(aperture, cover, paint, blades), in a window of 1400 × 900. Other work ran on the machine for a part of the runs, so
the table has the lowest and the highest value of the runs. The times start at the click or at the change.

| Iris hatch | 2 versions (6 runs) | 4 versions (3 runs) |
|---|---|---|
| size of a cell | 459 × 410 | 459 × 320 |
| first model there | 1.1 to 3.5 s | 1.2 to 1.3 s |
| all models there | 1.9 to 5.6 s | 2.7 to 3.6 s |
| a slider that changes a colour: the model follows after | 0.35 to 0.75 s | 0.31 to 0.35 s |
| a slider that changes the number of blades | 0.64 to 1.0 s | 0.60 to 0.65 s |
| a frame of all cells, sharp | 133 to 329 ms | 254 to 283 ms |
| page thread for that frame | 2 to 11 ms | 3 to 4 ms |
| frames for each second in a turn, with fewer pixels | 8 to 14 | 8 |
| Play: until the motion starts | 2.6 to 5.4 s | 4.4 to 4.6 s |
| Play: frames for each second, with fewer pixels | 9 to 16 | 9 |
| more memory in the graphics process | 75 to 79 MB | 133 to 134 MB |
| more WebGL contexts | 1 | 1 |

A turn and a clip use at least 40 % of the pixels of each side on this machine, and the picture is sharp again when they
end. The browser draws them on the cores. The table of a clip is one more compile for each version, and it
is made at the first Play. For a small design (a stool of 4 parts) the model follows a slider after 0.05 to 0.08 s.

## 8. Open questions

- Does the single agent of the chat also move to a branch? Today it edits the design on screen, and the person
  edits with it. Slice 3 must choose: one idea in place, or one idea on a branch.
- Two ideas can each have a good half. A merge of two branches is not part of this plan.
