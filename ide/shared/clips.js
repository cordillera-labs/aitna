/** The names of the clips of a program, in its order. A `sequence` is one too. */
export const clipNames = (channels) => [...new Set(channels.map((ch) => ch.clip).filter(Boolean))];

/** The name of a clip for a person: `gears__extend` is `extend` of the instance `gears`. */
export const clipTitle = (name) => name.split("__").map((part) => part.replaceAll("_", " ")).join(" \u00b7 ").replace(/^./, (c) => c.toUpperCase());

/**
 * The channels that a view plays: the clip `want`, or the first one of the program, with the `loop` lines outside
 * the clips. A program with no clip gives all its channels. `anim.rs::in_view` is the rule, and the tables of the
 * build follow it.
 */
export function shownChannels({ channels, params }, want) {
  const clips = clipNames(channels);
  const first = clips.includes(want) ? want : clips[0];
  if (!first) return channels;
  const once = ({ name, mode, domain }) => (mode ? mode === "once"
    : params[name]?.kind !== "angle" && !domain && !params[name]?.domain);
  return channels.filter((ch) => (ch.clip ? ch.clip === first : !once(ch)));
}

const OUTSIDE = ["loop", "once", "material", "material_once"];

/** The names of the clips of a GLB, without those of the motion outside each clip. */
export const animationNames = (animations) => animations.map(({ name }) => name).filter((name) => !OUTSIDE.includes(name));

/** The animations of a GLB that a view plays together: the clip `want`, or the first one, and the loop outside the clips. */
export function shownAnimations(animations, want) {
  const clips = animations.filter(({ name }) => !OUTSIDE.includes(name));
  const own = clips.find(({ name }) => name === want) ?? clips[0];
  const loop = animations.find(({ name }) => name === "loop");
  return own && loop ? [own, loop] : animations.slice(0, 1);
}
