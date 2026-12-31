/**
 * The motion of a model at a time of a clock: the place of each part that is not at rest.
 *
 * The main viewport has a phase and a play button for each channel. A view that shows several models has ONE clock,
 * and a channel starts at the value that the SOURCE gives it. Two versions of one design are therefore always at the
 * same phase, also when a version holds another value of the parameter that moves.
 *
 * A channel moves the joints and the parts that its table names (`tracks`). A channel that changes a SHAPE needs a
 * new model for each step: it stays at rest here.
 *
 * This module is PURE: no DOM and no Three.js.
 */
import { loopTimebase, matmul, partMotion, partWorlds, phaseOfValue, sweepValue, trackDofs } from "./pose.mjs";
import { followed } from "./slider-link.mjs";

const PERIOD = 1.6;                        // seconds, as in the main viewport
const flat = (id) => id.replaceAll("::", "__");

/** The joint that carries each part: `{ part name: joint id }`. */
export const ownersOf = (asset) =>
  Object.fromEntries(asset.parts.filter((p) => p.owner).map((p) => [flat(p.id), p.owner]));

/** What `poseAt` reads, or null when no channel of the model moves a part. */
export function rigOf(asset, tracks) {
  const joints = new Map(asset.joints.flatMap((j) => (j.dof ? [[j.dof, j.id], [j.id, j.id]] : [[j.id, j.id]])));
  const channels = asset.channels.map((ch) => {
    const param = asset.params[ch.name];
    const meta = { kind: param?.kind, domain: ch.domain || param?.domain || null, mode: ch.mode || "" };
    const joint = joints.get(ch.name) || null;
    const rest = joint ? asset.joints.find((j) => j.id === joint).rest ?? 0 : Number(param?.default ?? 0);
    return { name: ch.name, meta, joint, period: ch.period || PERIOD, start: phaseOfValue(meta, rest),
      joints: tracks?.channels?.[ch.name] || null, parts: tracks?.parts?.[ch.name] || null };
  }).filter((ch) => ch.joint || ch.joints || ch.parts);
  if (!channels.length) return null;
  return {
    channels, follow: (tracks?.follow ? tracks : followed(tracks))?.follow, joints: asset.joints,
    owner: ownersOf(asset),
    turning: new Set(asset.joints.filter((j) => !["slide", "travel"].includes(j.kind)).map((j) => j.id)),
    /** Seconds until all the channels are at their start again. */
    loop: loopTimebase(channels.map((ch) => ch.period)) || PERIOD,
  };
}

/**
 * The values of the clocks at `time`, for a build that takes them as params: `{ param: value }`. Each channel starts
 * at the start of its domain, as the clip of a GLB does. `only` names the channels that move something; a
 * channel that moves a joint directly is no param.
 */
export function clocksAt(asset, time, only = null) {
  return Object.fromEntries((asset?.channels ?? []).filter(({ name }) => asset.params[name] && (!only || only.has(name)))
    .map(({ name, domain, mode, period }) => {
      const { kind, domain: own } = asset.params[name];
      return [name, sweepValue({ kind, domain: domain || own || null, mode: mode || "" }, (time / (period || PERIOD)) % 1)];
    }));
}

const valuesAt = ({ channels }, time) => channels.map((ch) => sweepValue(ch.meta, (ch.start + time / ch.period) % 1));

/** The values of the joints that move, at `time` seconds: `{ joint id: value }`. */
export function dofsAt(rig, time, values = valuesAt(rig, time)) {
  const { channels, turning, follow } = rig;
  const dofs = {};
  channels.forEach((ch, i) => {
    if (ch.joint) dofs[ch.joint] = values[i];
    if (ch.joints) Object.assign(dofs, trackDofs(ch.joints, values[i], turning));
  });
  // the exact motion, where the build has it
  if (follow) Object.assign(dofs, follow((name) => values[channels.findIndex((ch) => ch.name === name)]));
  return dofs;
}

/** The matrices (row by row) of the parts at `time` seconds: Map part name -> 16 numbers. */
export function poseAt(rig, time) {
  const { channels, joints, owner } = rig;
  const values = valuesAt(rig, time);
  const places = partWorlds(joints, owner, dofsAt(rig, time, values));
  channels.forEach((ch, i) => {
    if (!ch.parts) return;
    for (const [id, move] of partMotion(ch.parts, values[i])) {
      const joint = places.get(flat(id));
      places.set(flat(id), joint ? matmul(joint, move) : move);
    }
  });
  return places;
}
