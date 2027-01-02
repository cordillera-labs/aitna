/**
 * The model of a program for a view outside the main viewport: a snapshot (`three-target.js`) when this browser
 * draws it, or else a GLB. `call` is a worker of the pool (`agent/pool.js`).
 *
 * Answers `{ ok, three | buf, review, opened }`, where `opened` is what the compile gave, or `{ ok: false, error }`.
 */
export async function buildModel(call, job, { direct, shaders, known = [] }) {
  const opened = await call({ op: "session_open", gen: 1, ...job });
  if (!opened.ok) return opened;
  let reply = direct ? await call({ op: "session_three", gen: 1, stage: "preview", size: 256, known, shaders })
    : { ok: false };
  if (!reply.ok) reply = await call({ op: "session_realize", gen: 1, stage: "preview", target: "three", size: 256 });
  return reply.ok ? { ...reply, opened: opened.value } : reply;
}
