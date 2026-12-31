/**
 * One agent at work on a branch of its own: `agent-plans/2026-12-30-parallel-agents.md`.
 *
 * A session OWNS its text, its revisions, its preview values, its pose, its versions and its cancel. It
 * imports no state of the page, and `deps` gives it no way to the design on screen:
 *
 *   lease({ signal })          a worker of the pool (`pool.js`)
 *   paint({ buf | three, pose })  -> { blob, parts } or { error }  (`painter.js`)
 *   look()                     -> { direct, shaders, timeoutMs }
 *   record(state, parent)      -> the new version, or null when nothing changed
 *   sheet(model, job, input, { client, signal })   the variation sheet of the agent (`sheet/agent.js`)
 *   changed()                  the card of the session changed
 *   drawn(id, blob)            the picture of a version
 *   reviewMs                   how long `realize` waits for a complete review (`review-rows.js`)
 *
 * `start` is `{ state: { path, source, files, params }, base, locked, tier }`: a copy of the version `base`. `path` is
 * the file name that the compiler sees.
 *
 * This module is PURE of the DOM: `test/unit/agent-session.test.mjs` runs sessions with a fake worker.
 */
import { buildModel } from "../build-model.js";
import { editMessage, rewriteMessage } from "../core-edit.js";
import { partWorlds, phaseOfValue, sweepValue } from "../../shared/pose.mjs";
import { reviewWithin } from "../review-rows.js";
import { refuseHeld, refuseValues } from "../sheet/sampler.js";
import { describeVariant, variantParamsOf } from "../variants.js";
import { createRevisions } from "./revisions.js";

const flat = (id) => id.replaceAll("::", "__");
const failed = (error) => ({ ok: false, error: String(error || "no answer").trim() });
const isBroken = (check) => !check.parsed || check.diagnostics.some((d) => d.severity === "error");

export function createSession({ start, deps, controller = new AbortController() }) {
  const { signal } = controller;
  const { path } = start.state;
  let source = start.state.source;
  let files = { ...start.state.files };
  let params = { ...start.state.params };
  const locked = new Set(start.locked || []);
  const revisions = createRevisions();
  const phases = new Map();                  // channel name -> phase
  const dofs = {};                           // joint id -> value
  const made = [];                           // the ids of its versions, oldest first
  let built = null;                          // the last compile: { key, check, asset }
  let shown = null;                          // the last picture: { key, blob, parts, … }
  let direct = true;
  let drawing = null, again = false;

  const deadline = () => performance.now() + deps.look().timeoutMs;
  const overlays = () => ({ ...files, [path]: source });
  const state = () => ({ path, source, files: { ...files }, params: { ...params } });
  const keyOf = (...more) => JSON.stringify([source, files, params, ...more]);

  /** Run `job(call)` on one worker of the pool. */
  async function onWorker(job) {
    const client = await deps.lease({ signal });
    const until = deadline();
    try { return await job((msg, onRows) => client.call(msg, until, onRows)); } finally { client.stop(); }
  }

  // Check and compile the text as it is now. A text that compiles is a version.
  async function compile() {
    const key = keyOf();
    if (built?.key === key) return built;
    const job = { source, path, overlays: overlays() };
    const now = state();
    const result = await onWorker(async (call) => {
      const checked = await call({ op: "check", ...job, styles: "" });
      if (!checked.ok) return { error: checked.error };
      const check = { parsed: checked.value.parsed !== false, diagnostics: checked.value.diagnostics || [] };
      if (isBroken(check)) return { check };
      const ir = await call({ op: "ir", ...job, params: now.params });
      const asset = ir.ok ? ir.value.asset : null;
      const refusal = asset ? refuseHeld(variantParamsOf(asset), now.params) : ir.error;
      if (!refusal) return { check, asset };
      // The checker found nothing, and the model refuses the values. The agent must read that too, and
      // `model` names the params, so the agent can set another value.
      const model = asset || (Object.keys(now.params).length
        && (await call({ op: "ir", ...job, params: {} })).value?.asset);
      return { model, check: { ...check, diagnostics: [...check.diagnostics,
        { code: asset ? "E-CONSTR" : "E-COMPILE", severity: "error", line: 0, col: 0, msg: refusal }] } };
    });
    if (result.error) throw new Error(result.error);
    built = { key, ...result };
    if (result.asset && !signal.aborted) {
      const version = await deps.record(now, made.at(-1) ?? start.base);
      if (version) { made.push(version.id); draw(); }
      deps.changed();
    }
    return built;
  }

  // The joints and the channels as the agent set them.
  const metaOf = (asset, ch) => ({ kind: asset.params[ch.name]?.kind,
    domain: ch.domain || asset.params[ch.name]?.domain || null, mode: ch.mode || "" });
  const channelValues = (asset) => Object.fromEntries(asset.channels.filter((ch) => phases.has(ch.name))
    .map((ch) => [ch.name, sweepValue(metaOf(asset, ch), phases.get(ch.name))]));
  function poseOf(asset) {
    const set = Object.fromEntries(Object.entries(dofs).filter(([id]) => asset.joints.some((j) => j.id === id)));
    if (!Object.keys(set).length) return [];
    const owner = Object.fromEntries(asset.parts.filter((p) => p.owner).map((p) => [flat(p.id), p.owner]));
    const rest = partWorlds(asset.joints, owner, {});
    return [...partWorlds(asset.joints, owner, set)].map(([name, posed]) => [name, rest.get(name), posed]);
  }

  // Build the text as it is now, and draw it. One picture for each text and pose.
  async function picture({ posed = true } = {}) {
    const { asset } = await compile();
    if (!asset) return failed("the design did not compile. Run check first");
    const values = posed ? channelValues(asset) : {};
    const key = keyOf(values, posed ? dofs : {});
    if (shown?.key === key) return shown;
    const { shaders, direct: canDirect } = deps.look();
    const job = { source, path, overlays: overlays(), params: { ...params, ...values } };
    const make = (useDirect) => onWorker(async (call) => {
      const reply = await buildModel(call, job, { direct: useDirect, shaders });
      return reply.ok ? { ...reply, drops: reply.opened.drops || [],
        pose: posed && reply.three ? poseOf(reply.opened.asset) : [] } : reply;
    });
    let reply = await make(direct && canDirect);
    if (!reply.ok) return failed(reply.error);
    let drawn = await deps.paint(reply);
    if (drawn.error && reply.three) {        // the driver refused a pattern: the GLB has a raster for it
      direct = false;
      reply = await make(false);
      if (!reply.ok) return failed(reply.error);
      drawn = await deps.paint(reply);
    }
    if (drawn.error) return failed(drawn.error);
    const result = { ok: true, key, ...drawn, advisories: reply.review.advisories, drops: reply.drops };
    if (!signal.aborted) shown = result;
    return result;
  }

  // The picture of the card. Only the newest version counts, and one is drawn at a time.
  async function draw() {
    if (drawing) { again = true; return; }
    drawing = (async () => {
      do {
        again = false;
        const id = made.at(-1);
        const now = await picture({ posed: false }).catch(failed);
        if (now.ok && id === made.at(-1) && !signal.aborted) deps.drawn(id, now.blob);
      } while (again && !signal.aborted);
    })();
    await drawing;
    drawing = null;
  }

  const revision = () => revisions.of("", source);
  function stale(named) {
    const now = revisions.conflict(named, "", source);
    return now && { ok: false, conflict: { path, ...now } };
  }
  // Let the core make a new text from the text of this session.
  async function change(named, message) {
    const old = stale(named);
    if (old) return old;
    const { path: file, message: msg } = message({ path, source, overlays: overlays() });
    const reply = await onWorker((call) => call(msg));
    if (!reply.ok) return failed(reply.error);
    if (file === path) source = reply.value.source;
    else files = { ...files, [file]: reply.value.source };
    await compile();
    return { ok: true, revision: revision(), line: reply.value.let_line ?? null };
  }
  const paramTable = (asset) => ({ params: variantParamsOf(asset), overrides: params, locked });

  const host = {
    getSource: () => ({ path, source, revision: revision() }),
    async setSource(text, named) {
      const old = stale(named);
      if (old) return old;
      source = text;
      const { check } = await compile();
      return { ok: true, revision: revision(), ...check };
    },
    check: async () => (await compile()).check,
    editSource: (op, args, named) => change(named, (now) => editMessage({ ...args, op, ...now })),
    applyRewrite: (op, args, named) => change(named, (now) => rewriteMessage(op, { ...args, ...now })),
    async realizeSummary() {
      const now = await picture({ posed: false });
      if (!now.ok) return now;
      // the end of the lease stops a review that still runs
      const review = await onWorker((call) => reviewWithin((onRows) =>
        call({ op: "review", source, path, params, overlays: overlays(), tier: start.tier }, onRows), deps.reviewMs));
      const { parts } = now;
      const edge = (pick, key) => [0, 1, 2].map((axis) => pick(...parts.map((p) => p[key][axis])));
      return { ok: true, parts, bounds: parts.length ? [...edge(Math.min, "min"), ...edge(Math.max, "max")] : null,
        advisories: [...now.advisories, ...(review.ok ? review.value.advisories || [] : [])],
        not_run: review.ok ? review.value.not_run || [] : [{ code: "*", reason: "error", msg: review.error }] };
    },
    async outline() {
      const r = await onWorker((call) => call({ op: "outline", source }));
      return r.ok ? { ok: true, outline: r.value.outline } : failed(r.error);
    },
    async probe(line, col) {
      const r = await onWorker((call) => call({ op: "probe", source, line: Number(line) || 1, col: Number(col) || 1 }));
      return r.ok ? { ok: true, probe: r.value.probe } : failed(r.error);
    },
    async poseState() {
      const { asset } = await compile();
      return {
        channels: (asset?.channels || []).map((ch) => ({ name: ch.name, playing: false, period: ch.period || 1.6,
          phase: phases.get(ch.name) ?? phaseOfValue(metaOf(asset, ch), asset.params[ch.name]?.default ?? 0) })),
        joints: (asset?.joints || []).map((j) => ({ id: j.id, kind: j.kind, dof: dofs[j.id] ?? j.rest ?? 0 })),
      };
    },
    async setPose({ channel, phase, joint, value }) {
      const { asset } = await compile();
      if (!asset) return failed("the design did not compile. Run check first");
      if (channel != null) {
        if (!asset.channels.some((ch) => ch.name === channel)) return failed(`no channel named ${channel}`);
        phases.set(channel, Math.max(0, Math.min(1, Number(phase) || 0)));
        return { ok: true, channel, phase: phases.get(channel) };
      }
      if (joint == null) return failed("give either a channel with a phase, or a joint with a value");
      if (!asset.joints.some((j) => j.id === joint)) return failed(`no joint named ${joint}`);
      if (!direct || !deps.look().direct) return failed("this browser draws only the rest pose of a joint here. Set a channel");
      dofs[joint] = Number(value) || 0;
      return { ok: true, joint, value: dofs[joint] };
    },
    async setParams(values) {
      const { asset, model } = await compile();
      if (!asset && !model) return failed("Fix the checker errors first.");
      const own = variantParamsOf(asset || model);
      const refusal = refuseValues(own, locked, params, values);
      if (refusal) return failed(refusal);
      const was = Object.fromEntries(Object.keys(own).map((name) => [name, describeVariant(name, own[name], params).value]));
      const before = params;
      params = { ...params };
      for (const [name, value] of Object.entries(values)) {
        if (value === describeVariant(name, own[name]).defaultValue) delete params[name];
        else params[name] = value;
      }
      const after = await compile();
      if (!after.asset) {
        params = before;
        return failed(`the model does not build with these values, so they are not set: ${after.check.diagnostics.at(-1)?.msg}`);
      }
      return { ok: true, params: Object.entries(variantParamsOf(after.asset)).map(([name, meta]) => {
        const { value, defaultValue, pick } = describeVariant(name, meta, params);
        return { name, value, ...(was[name] === value ? {} : { was: was[name] }), default: defaultValue,
          ...(pick ? { options: meta.options } : {}), locked: locked.has(name) };
      }) };
    },
    async sampleSheet(input) {
      const { asset } = await compile();
      if (!asset) return failed("Fix the checker errors first.");
      return deps.sheet(paramTable(asset), { source, path, overlays: overlays(), shape: asset.shape, target: "three" }, input,
        { signal, client: (onCrash) => deps.lease({ signal, onCrash }) });
    },
    async screenshot() {
      const now = await picture();
      if (!now.ok) return { error: now.error };
      const bytes = new Uint8Array(await now.blob.arrayBuffer());
      let binary = "";
      for (let i = 0; i < bytes.length; i += 0x8000) binary += String.fromCharCode(...bytes.subarray(i, i + 0x8000));
      return { mediaType: now.blob.type || "image/png", base64: btoa(binary) };
    },
  };

  return {
    host,
    signal,
    base: start.base,
    versions: made,
    /** The last version that it made, or null. */
    get tip() { return made.at(-1) ?? null; },
    state,
    /** The text as it is now has an error. */
    isBroken: () => built?.key !== keyOf() || !built.asset,
    /** Stop the model call, the compile that runs, and all that waits. */
    cancel: () => controller.abort(),
    /** Resolves when no picture is on its way. */
    settled: async () => { while (drawing) await drawing; },
  };
}
