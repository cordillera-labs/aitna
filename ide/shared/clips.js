/**
 * The channels that a view plays: the first clip of the program, with the `loop` lines outside the clips. A program
 * with no clip gives all its channels. `anim.rs::in_view` is the rule, and the tables of the build follow it.
 */
export function shownChannels({ channels, params }) {
  const first = channels.find((ch) => ch.clip)?.clip;
  if (!first) return channels;
  const once = ({ name, mode, domain }) => (mode ? mode === "once"
    : params[name]?.kind !== "angle" && !domain && !params[name]?.domain);
  return channels.filter((ch) => (ch.clip ? ch.clip === first : !once(ch)));
}

/** The animations of a GLB that a view plays together. */
export function shownAnimations(animations) {
  const own = animations.find(({ name }) => !["loop", "once", "material", "material_once"].includes(name));
  const loop = animations.find(({ name }) => name === "loop");
  return own && loop ? [own, loop] : animations.slice(0, 1);
}
