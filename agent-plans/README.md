# agent-plans/

Design threads too large for a single entry in `DECISIONS.md` / `DEFERRED.md` /
`TECH_DEBT.md` / `TODO.md`, but not part of the normative `spec/`.

## Layout

- **Active plans** live at the top level of this folder — design threads that
  are still open, still being built, or whose implementation is deliberately
  deferred.
- **`completed/`** holds plans whose build is finished. They are **retained,
  not deleted** — a finished plan is still useful, because it explains the
  reasoning (the rejected alternatives, the red-team passes, the file:line
  evidence) that a `DECISIONS.md`/`DEFERRED.md` one-liner doesn't have room
  for. Move a plan here once its build steps are shipped; don't delete it.
- **`superseded/`** holds plans that another plan REPLACED before they were
  built. They are retained for the same reason, as the record of the request
  and the reasoning it started. Each one opens with a SUPERSEDED notice that
  names its replacement and where the two differ. Do not implement from a file
  here; follow the notice to the live plan.

## Filename convention

`YYYY-MM-DD-kebab-slug.md`, where the date is the plan's **original creation
date** (when the design thread started), not the date it was last edited or
completed.

## What these files are (and aren't)

Every plan here is a **design thread with its own conventions** — usually a
`**Status:**` line near the top and a "how this file retires" note. They are
**not** rewritten into an implementation-checklist/TDD schema; each is kept in
whatever structure its author used (survey + decisions + build order + risks,
red-team passes folded in, etc.).

**Nothing in a plan file is ratified on its own.** A plan records the
reasoning that led to a decision, but the decision itself — once made — is
recorded in [`DECISIONS.md`](../DECISIONS.md) (ratified, "we chose X because
Y") or [`DEFERRED.md`](../DEFERRED.md) (deliberately parked, with a trigger).
Always check a plan's `Status:` line against those two files before treating
anything in it as current design intent — a plan can be superseded, narrowed,
or partially shipped without every sentence in the file having been updated to
say so.
