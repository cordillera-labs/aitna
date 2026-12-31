/**
 * The control of a pick: a radio group of tiles. A Material or a Vec3 has a coloured square
 * on each tile, a Solid or a Shape a small picture. `pictures.get(param, option)` answers
 * `null` (not made yet), `{ colour }`, `{ url }` or `{ reason }`; `pictures.js` makes them.
 */
import { radioTarget } from "../../shared/picks.js";

function paint(tile, picture) {
  const { option } = tile.dataset;
  const square = tile.firstElementChild;
  tile.dataset.state = !picture ? "waiting" : picture.colour || picture.url ? "ready" : "failed";
  square.style.backgroundColor = picture?.colour || "";
  square.style.backgroundImage = picture?.url ? `url("${picture.url}")` : "";
  tile.title = picture?.reason ? `${option}: ${picture.reason}` : option;
}

/** Build the group. A click or a key calls `onChange` once, and not for the option it has. */
export function pickControl({ name, look, options, value }, onChange, pictures) {
  const group = document.createElement("div");
  group.className = "pick-options";
  group.dataset.look = look;
  group.setAttribute("role", "radiogroup");
  group.setAttribute("aria-label", name);
  const tiles = options.map((option) => {
    const tile = document.createElement("button");
    tile.type = "button";
    tile.className = "pick-option";
    tile.dataset.param = name;
    tile.dataset.option = option.value;
    tile.setAttribute("role", "radio");
    tile.setAttribute("aria-label", option.label);
    const square = document.createElement("span");
    square.className = "pick-square";
    const text = document.createElement("span");
    text.className = "pick-name";
    text.textContent = option.label;
    tile.append(square, text);
    paint(tile, pictures?.get(name, option.value));
    return tile;
  });
  let at = options.findIndex((option) => option.value === value);
  const show = () => tiles.forEach((tile, i) => {
    tile.setAttribute("aria-checked", String(i === at));
    tile.tabIndex = i === Math.max(0, at) ? 0 : -1;
  });
  const choose = (i) => {
    if (i === at) return;
    at = i;
    show();
    onChange(name, options[i].value);
  };
  tiles.forEach((tile, i) => tile.addEventListener("click", () => choose(i)));
  group.addEventListener("keydown", (event) => {
    if (event.ctrlKey || event.metaKey || event.altKey) return;
    const from = tiles.indexOf(event.target);
    const to = from < 0 ? null : radioTarget(event.key, from, tiles.length);
    if (to === null) return;
    event.preventDefault();
    tiles[to].focus();
    choose(to);
  });
  show();
  group.append(...tiles);
  return group;
}

/** Show the pictures that arrived after the group was built. */
export function paintPicks(container, pictures) {
  for (const tile of container?.querySelectorAll(".pick-option") || [])
    paint(tile, pictures.get(tile.dataset.param, tile.dataset.option));
}

/**
 * The pane builds its controls again after each compile. Call this before, and the answer
 * after: the keyboard focus then stays on the pick that had it.
 */
export function keepPickFocus(container) {
  const tile = document.activeElement?.closest?.(".pick-option");
  if (!tile || !container.contains(tile)) return () => {};
  const { param, option } = tile.dataset;
  return () => [...container.querySelectorAll(".pick-option")]
    .find((t) => t.dataset.param === param && t.dataset.option === option)
    ?.focus({ preventScroll: true });
}
