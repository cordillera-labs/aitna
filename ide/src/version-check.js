// Pure logic for the build-update notice (plan §8, "Cache invalidation and
// the update notice", agent-plans/2026-08-08-static-serverless-ide.md).
// Kept apart from `main.js` so the throttle/compare/dismiss rules are
// unit-testable with no DOM, no fetch, and no wasm.

// Minimum time between focus-triggered checks. Focus is the only trigger —
// there is no polling loop — but a visitor who alt-tabs constantly must not
// turn that into a request storm.
export const CHECK_INTERVAL_MS = 5 * 60 * 1000; // 5 minutes

// True once enough time passed since the last check to check again. `null`
// (never checked) always passes.
export function shouldCheck(lastCheckedAt, now, intervalMs = CHECK_INTERVAL_MS) {
  if (lastCheckedAt == null) return true;
  return now - lastCheckedAt >= intervalMs;
}

// True when the remote build id disagrees with the running build id. A
// falsy or missing remote id (fetch failed, offline, malformed JSON) is
// never "stale" — a bad read must fail silently, never nag.
export function isStale(currentBuildId, remoteBuildId) {
  return typeof remoteBuildId === "string" && remoteBuildId.length > 0
    && remoteBuildId !== currentBuildId;
}

// True when the notice for THIS remote build id should (re)appear: either
// it was never dismissed, or the visitor dismissed a notice for a
// DIFFERENT build id — a newer one landed since then. Dismissing the
// notice for build B must not suppress a later notice for build C.
export function shouldNotify(dismissedBuildId, remoteBuildId) {
  return dismissedBuildId !== remoteBuildId;
}
