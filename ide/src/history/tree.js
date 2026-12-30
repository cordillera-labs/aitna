/**
 * Walks over the versions of a design, and the places of their cards in the tree.
 *
 * This module is PURE: no DOM, no storage. `test/fixtures/history/tree.json` holds its cases.
 * A version here needs only `id`, `parents`, `at`, `by`, `turn`, and the marks `checkpoint`,
 * `star`, `name`, `archived`.
 */
const WHO = { human: "you", agent: "agent", sampler: "random" };
export const whoText = (by) => WHO[by] || by;

/** A checkpoint is a full card. Every other version is a small edit. */
export const isCheckpoint = (v) => !!(v.checkpoint || v.star || v.name || !v.parents.length);

/** The text of a row: "6 small edits · you", or "4 · agent, 2 · you". */
export function rowText(versions) {
  const count = new Map();
  for (const { by } of versions) count.set(by, (count.get(by) || 0) + 1);
  const n = versions.length;
  if (count.size === 1) return `${n} small edit${n === 1 ? "" : "s"} · ${whoText(versions[0].by)}`;
  return [...count].sort(([, a], [, b]) => b - a).map(([by, k]) => `${k} · ${whoText(by)}`).join(", ");
}

/** Oldest first. The id decides between two versions of one millisecond. */
export const byAge = (a, b) => a.at - b.at || (a.id < b.id ? -1 : a.id > b.id ? 1 : 0);

/** `{ roots, kids }`: the versions with no known parent, and the children of each id. */
export function childrenOf(versions) {
  const list = [...versions].sort(byAge);
  const known = new Set(list.map((v) => v.id));
  const kids = new Map(list.map((v) => [v.id, []]));
  const roots = [];
  for (const v of list) {
    const parent = v.parents[0];
    if (parent !== undefined && known.has(parent) && parent !== v.id) kids.get(parent).push(v.id);
    else roots.push(v.id);
  }
  return { roots, kids };
}

/**
 * The versions, and one more item for each agent in `agents` that has a card of its own: an agent at work, or one that
 * ended with no version. `agents` are `{ id, base, tip, turn, state, at }`. The item stands below the last version of the
 * agent, and its id is `agent:` and the id of the agent. A branch has the time of the start of its agent, so
 * the branches do not change places when a first version arrives.
 */
export function withAgents(versions, agents = []) {
  const started = new Map(agents.map((a) => [a.turn, a.at]));
  const placed = [...versions].map((v) => (started.has(v.turn) ? { ...v, at: started.get(v.turn) } : v));
  return [...placed, ...agents.filter((a) => a.state === "working" || !a.tip).map((a) => (
    { id: `agent:${a.id}`, parents: [a.tip || a.base], at: a.at, by: "agent", turn: a.turn, checkpoint: true }))];
}

/** The versions with no child: the ends of the branches. */
export function tipsOf(versions) {
  const { kids } = childrenOf(versions);
  return [...kids].filter(([, list]) => !list.length).map(([id]) => id);
}

/**
 * The versions to see side by side: the ends of the branches that are not archived, the newest `most` of them,
 * from the oldest to the newest.
 */
export function ideasOf(versions, most = 4) {
  const live = [...versions].filter((v) => !v.archived);
  const tips = new Set(tipsOf(live));
  return live.filter((v) => tips.has(v.id)).sort(byAge).slice(-most).map((v) => v.id);
}

/** The versions from the first one to `id`, which is the last item. */
export function lineTo(versions, id) {
  const by = new Map([...versions].map((v) => [v.id, v]));
  const out = [];
  for (let at = by.get(id); at && !out.includes(at.id); at = by.get(at.parents[0])) out.unshift(at.id);
  return out;
}

/**
 * The cards of the tree.
 *
 *   `keep`      ids that always have a card (the current version, the one on screen)
 *   `archived`  show the archived versions too
 *   `steps`     open every row
 *   `opened`    ids of versions: the row that holds one of them is open
 *
 * A checkpoint is a card. A small edit is a card when it is the end of a branch, when a branch
 * starts at it, or when it is in `keep`. The other small edits are in a RUN: small edits one
 * below the other, with nothing else between them. A request to an agent starts a new run, so
 * the edits before it do not mix with the edits of the request. A run has one row. An open row
 * has the cards of its edits below it.
 *
 * Answers `{ items, rows, columns }`. An item is `{ id, kind, ids, row, column, parent }`. `kind`
 * is "checkpoint", "small" or "row", `ids` are the versions of the item, and `parent` is the `id` of
 * the item above, or null. The id of a card is the id of its version. The id of a row is
 * `row:` and the id of its first version, and an open row has `open: true`.
 *
 * THE LAW OF THE PLACES. A child is one row below its parent. The first child is in the column
 * of its parent, so a line of work with no branch is a straight line. A later child is to the
 * right of everything that its older brothers have on the same rows. No two lines of the
 * drawing therefore cross.
 */
export function layoutTree(versions, { keep = [], archived = false, steps = false, opened = [] } = {}) {
  const by = new Map([...versions].map((v) => [v.id, v]));
  const { roots, kids } = childrenOf(by.values());
  const kept = new Set(keep), wanted = new Set(opened);
  const order = [];                                   // parents before children
  for (const stack = [...roots].reverse(); stack.length;) {
    const id = stack.pop();
    order.push(id);
    stack.push(...[...kids.get(id)].reverse());
  }
  // An archived version stays while a version below it is shown: the tree keeps one piece.
  const shown = new Set();
  for (const id of [...order].reverse())
    if (archived || !by.get(id).archived || kept.has(id) || kids.get(id).some((k) => shown.has(k)))
      shown.add(id);
  const below = (id) => kids.get(id).filter((k) => shown.has(k));

  const inRun = (id) => below(id).length === 1 && !isCheckpoint(by.get(id));
  const goesOn = (id, next) => inRun(next) && (!by.get(next).turn || by.get(next).turn === by.get(id).turn);
  const items = new Map();
  const itemOf = new Map();
  const add = (id, kind, ids, more) => {
    const parent = itemOf.get(by.get(ids[0]).parents[0]) ?? null;
    items.set(id, { id, kind, ids, row: 0, column: 0, parent, ...more });
    for (const one of ids) itemOf.set(one, id);
  };
  const card = (id) => add(id, isCheckpoint(by.get(id)) ? "checkpoint" : "small", [id]);
  for (const id of order) {
    if (!shown.has(id) || itemOf.has(id)) continue;
    if (!inRun(id)) { card(id); continue; }
    const run = [id];
    for (let next = below(id)[0]; goesOn(run.at(-1), next); [next] = below(next)) run.push(next);
    if (steps || run.some((one) => wanted.has(one))) {
      add(`row:${id}`, "row", run, { open: true });
      run.forEach((one, i) => {
        card(one);
        if (!i) items.get(one).parent = `row:${id}`;
      });
      continue;
    }
    for (let i = 0; i < run.length;) {
      if (kept.has(run[i])) { card(run[i++]); continue; }
      const from = i;
      while (i < run.length && !kept.has(run[i])) i++;
      add(`row:${run[from]}`, "row", run.slice(from, i));
    }
  }

  const under = new Map([...items.keys()].map((id) => [id, []]));
  for (const item of items.values()) if (item.parent) under.get(item.parent).push(item.id);
  // From the bottom up: the right edge of each subtree on each row below its top, and the
  // place of a subtree relative to its parent.
  const edge = new Map(), shift = new Map();
  const place = (list) => {
    const right = [];
    for (const id of list) {
      const mine = edge.get(id);
      let at = 0;
      for (let r = 0; r < Math.min(mine.length, right.length); r++) at = Math.max(at, right[r] + 1);
      shift.set(id, at);
      for (let r = 0; r < mine.length; r++) right[r] = Math.max(right[r] ?? 0, mine[r] + at);
      edge.delete(id);
    }
    return right;
  };
  const ids = [...items.keys()];
  for (const id of [...ids].reverse()) {
    const right = place(under.get(id));
    right.unshift(0);
    edge.set(id, right);
  }
  const all = place(ids.filter((id) => !items.get(id).parent));
  for (const id of ids) {
    const item = items.get(id);
    const up = items.get(item.parent);
    item.row = up ? up.row + 1 : 0;
    item.column = (up ? up.column : 0) + shift.get(id);
  }
  return { items: [...items.values()], rows: all.length, columns: Math.max(0, ...all.map((c) => c + 1)) };
}

/** The item that an arrow key goes to from `id`, or null. */
export function neighbour({ items }, id, key) {
  const here = items.find((item) => item.id === id);
  if (!here) return null;
  const nearest = (list) => list.sort((a, b) => Math.abs(a.row - here.row) - Math.abs(b.row - here.row)
    || Math.abs(a.column - here.column) - Math.abs(b.column - here.column))[0]?.id ?? null;
  if (key === "ArrowUp") return here.parent;
  if (key === "ArrowDown") return items.filter((i) => i.parent === id).sort((a, b) => a.column - b.column)[0]?.id ?? null;
  if (key === "ArrowLeft") return nearest(items.filter((i) => i.column < here.column && i.row <= here.row));
  if (key === "ArrowRight") return nearest(items.filter((i) => i.column > here.column));
  if (key === "Home") return items[0].id;
  if (key === "End") return items.reduce((a, b) => (b.row > a.row ? b : a)).id;
  return null;
}
