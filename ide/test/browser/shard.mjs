// `node test/browser/shard.mjs 2/5`: the browser tests of one of the five machines of CI. The
// files of one machine run one after the other, as in `npm run test:browser`, because a test
// measures time. The first machines take the slow files by name; the last one takes each file
// that no machine names, so a new file runs with no change here. The times are medians of five
// runs on 2027-01-01, and the last machine takes 195 s. A machine needs 45 s more before its first test.
import { spawnSync } from "node:child_process";
import { readdirSync } from "node:fs";

const SLOW = [
  ["xray", "shader-kernels"],                                                   // 198 s
  ["history", "ide-regressions"],                                               // 199 s
  ["live-edit", "page-policy", "side-by-side"],                                 // 199 s
  ["phone-and-export", "instant-sliders", "direct-viewport", "variation-sheet"], // 203 s
];
const here = new URL("./", import.meta.url).pathname;
const all = readdirSync(here).filter((f) => f.endsWith(".test.mjs"));
const named = SLOW.map((names) => names.map((n) => `${n}.test.mjs`));
const lost = named.flat().filter((f) => !all.includes(f));
if (lost.length) throw new Error(`no such test file: ${lost.join(", ")}`);
const shards = [...named, all.filter((f) => !named.flat().includes(f))];

const [, at, of] = /^(\d+)\/(\d+)$/.exec(process.argv[2] || "") || [];
if (Number(of) !== shards.length || !shards[at - 1])
  throw new Error(`usage: shard.mjs N/${shards.length}`);
const { status } = spawnSync(process.execPath,
  ["--test", "--test-concurrency=1", ...shards[at - 1].map((f) => here + f)], { stdio: "inherit" });
process.exit(status ?? 1);
