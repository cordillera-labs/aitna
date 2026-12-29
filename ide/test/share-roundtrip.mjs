/**
 * Share-link round trip (plan `agent-plans/2026-08-08-static-serverless-ide.md`
 * §6, Part 7) — pure node, no browser: `src/share.js` runs unchanged in both,
 * since it is Web Streams + `btoa`/`atob`, and node ships both.
 *
 *   1. encode → decode is byte-identical for `src`, over a spread of corpus
 *      assets including the LARGEST one in the corpus.
 *   2. The measured encoded length is reported against the plan's §6.2
 *      figures (measured there with `zlib.deflateRawSync` at level 9, no
 *      version prefix and no `view` object — a bare-`src` baseline).
 *   3. The 8,000-character cap refuses rather than truncating.
 *   4. An unknown version prefix refuses without attempting to parse.
 *
 *     node ide/test/share-roundtrip.mjs
 */
import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { CAP_CHARS, decodeShare, encodeShare } from "../src/share.js";

const HERE = dirname(fileURLToPath(import.meta.url));
const ROOT = join(HERE, "..", "..");

let fails = 0;
const check = (name, cond, detail = "") => {
  if (cond) console.log(`  ok    ${name}`);
  else { fails++; console.log(`  FAIL  ${name}  ${detail}`); }
};

// [repo-relative path, the plan's §6.2 bare-`src` character count]. `hexapod` was
// here until it became a showcase: its source is over the cap, like the harbor
// crane of the gallery, and the refusal below covers that case.
const ASSETS = [
  ["aitna/gallery/faceted_gem.aitna", 579],
  ["aitna/eval/programs/gear_spinner_beacon.aitna", 4108],
  ["aitna/eval/programs/harbor_crane.aitna", 5872],   // corpus maximum
];

console.log("-- round trip: bare src (plan §6.2 baseline) --------------------");
for (const [rel, planChars] of ASSETS) {
  const src = readFileSync(join(ROOT, rel), "utf8");
  const r = await encodeShare({ v: 1, src });
  check(`${rel}: encode succeeds`, r.ok, r.reason || "");
  if (!r.ok) continue;
  const d = await decodeShare(r.fragment);
  check(`${rel}: decodes back to byte-identical src`, d.ok && d.value.src === src);
  console.log(`        ${src.length} B raw → ${r.length} chars `
    + `(plan baseline ${planChars}, delta ${r.length - planChars >= 0 ? "+" : ""}${r.length - planChars})`);
  check(`${rel}: under the ${CAP_CHARS}-char cap`, r.length < CAP_CHARS);
}

console.log("-- round trip: realistic payload (src + view) --------------------");
for (const [rel] of ASSETS) {
  const src = readFileSync(join(ROOT, rel), "utf8");
  const payload = {
    v: 1,
    name: rel.split("/").pop(),
    src,
    view: {
      camera: { pos: [1.234, -2.345, 0.876], target: [0, 0, 0.15] },
      profile: "generic",
      params: { tooth_count: 20, beam: 0.4 },
      anim: { playing: true, phase: { spin: 0.417, pulse: 0.9 } },
    },
  };
  const r = await encodeShare(payload);
  check(`${rel}: encode succeeds`, r.ok, r.reason || "");
  if (!r.ok) continue;
  const d = await decodeShare(r.fragment);
  check(`${rel}: full payload round-trips byte-identical`,
    d.ok && d.value.src === src && d.value.name === payload.name
    && JSON.stringify(d.value.view) === JSON.stringify(payload.view));
  console.log(`        ${r.length} chars, cap ${CAP_CHARS}`);
}

console.log("-- refusals --------------------------------------------------------");
{
  // A payload whose compressed form cannot fit under the cap: incompressible
  // random-looking text, sized well past the corpus maximum.
  const big = Array.from({ length: 40000 }, () => Math.random().toString(36)[2] || "x").join("");
  const r = await encodeShare({ v: 1, src: big });
  check("an oversized payload refuses rather than truncating", !r.ok && /too large/.test(r.reason || ""));
}
{
  const d = await decodeShare("z9.not-a-real-payload");
  check("an unknown version prefix refuses without attempting a parse",
    !d.ok && /newer version/.test(d.reason || ""));
}
{
  const d = await decodeShare("a1.not-valid-base64url-deflate!!");
  check("a corrupted payload refuses cleanly (never a mangled parse)", !d.ok);
}
{
  const d = await decodeShare("");
  check("an empty fragment refuses cleanly", !d.ok);
}

if (fails) { console.error(`\n${fails} share-roundtrip check(s) failed`); process.exit(1); }
console.log("\nshare-roundtrip: OK");
