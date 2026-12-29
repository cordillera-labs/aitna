/**
 * Walks over the versions of a design, and the places of their cards in the tree.
 *
 * This module is PURE: no DOM, no storage. `test/fixtures/history/tree.json` holds its cases.
 * A version here needs only `id`, `parents`, `at`, and the marks `star`, `name`, `archived`.
 */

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

/** The versions with no child: the ends of the branches. */
export function tipsOf(versions) {
  const { kids } = childrenOf(versions);
  return [...kids].filter(([, list]) => !list.length).map(([id]) => id);
}

/** The versions from the first one to `id`, which is the last item. */
export function lineTo(versions, id) {
  const by = new Map([...versions].map((v) => [v.id, v]));
  const out = [];
  for (let at = by.get(id); at && !out.includes(at.id); at = by.get(at.parents[0])) out.unshift(at.id);
  return out;
}

const RUN = 3;                     // a shorter row of plain steps is not folded

/**
 * The cards of the tree.
 *
 *   `keep`      ids that are always shown (the current version, the one on screen)
 *   `archived`  show the archived versions too
 *   `fold`      put a row of RUN or more plain steps into one item. A plain step has one
 *               child, no star, no name, and is not in `keep`
 *   `unfolded`  first ids of the runs that the reader opened
 *
 * Answers `{ items, rows, columns }`. An item is `{ id, ids, row, column, parent }`: `ids` has
 * more than one id for a folded run, and `parent` is the `id` of the item above, or null.
 *
 * THE LAW OF THE PLACES. A child is one row below its parent. The first child is in the column
 * of its parent, so a line of work with no branch is a straight line. A later child is to the
 * right of everything that its older brothers have on the same rows. No two lines of the
 * drawing therefore cross.
 */
export function layoutTree(versions, { keep = [], archived = false, fold = false, unfolded = [] } = {}) {
  const by = new Map([...versions].map((v) => [v.id, v]));
  const { roots, kids } = childrenOf(by.values());
  const kept = new Set(keep), opened = new Set(unfolded);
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

  const plain = (id) => {
    const v = by.get(id);
    return below(id).length === 1 && !v.star && !v.name && !kept.has(id) && !roots.includes(id);
  };
  const items = new Map();
  const itemOf = new Map();
  for (const id of order) {
    if (!shown.has(id) || itemOf.has(id)) continue;
    const ids = [id];
    if (fold && plain(id) && !opened.has(id)) {
      for (let next = below(id)[0]; plain(next) && !opened.has(next); [next] = below(next)) ids.push(next);
      if (ids.length < RUN) ids.length = 1;
    }
    const parent = by.get(id).parents[0];
    const item = { id, ids, row: 0, column: 0, parent: itemOf.get(parent) ?? null };
    items.set(id, item);
    for (const one of ids) itemOf.set(one, id);
    // The steps of a run that is too short to fold, or that the reader opened, stay single.
    if (ids.length === 1 && fold && opened.has(id))
      for (let next = below(id)[0]; next !== undefined && plain(next); [next] = below(next)) opened.add(next);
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
