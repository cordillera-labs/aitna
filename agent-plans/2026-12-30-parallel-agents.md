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
4. **The ideas side by side**, as live models with sliders. To measure: how many the browser holds with the
   iris hatch, and what the others show above that number.

## 7. Open questions

- Does the single agent of the chat also move to a branch? Today it edits the design on screen, and the person
  edits with it. Slice 3 must choose: one idea in place, or one idea on a branch.
- Two ideas can each have a good half. A merge of two branches is not part of this plan.
