import { copyFileSync, writeFileSync } from "node:fs";
import { defineConfig } from "vite";
import { hostHeadersPlugin } from "./tools/headers.mjs";
import { getBuildId, getWasmVersion } from "./tools/build-info.mjs";
import { optionalServiceProbePlugin } from "./tools/optional-service-probe.mjs";

// Dev: `pnpm dev` proxies /api to the aitna service (python -m aitna.service).
// Prod: `pnpm build` → dist/, served BY the service via --ui ide/dist (same
// origin, no proxy needed).
//
// The build id is computed once per Vite process and baked into the bundle
// (below) AND written unhashed to `dist/version.json` (plan §8, "Cache
// invalidation and the update notice"). The two copies must agree — a
// running page compares its own baked-in id against the file's — so both
// come from this one call.
const BUILD_ID = getBuildId();
const WASM_VERSION = getWasmVersion();

// Writes the unhashed `dist/version.json` a running page polls on focus.
// Runs only for `vite build` (via `closeBundle`); the dev server serves no
// `dist/`, and the focus check tolerates a missing file silently.
function versionJsonPlugin() {
  return {
    name: "aitna-version-json",
    apply: "build",
    closeBundle() {
      // `build.outDir` is "dist" below, resolved against this file's
      // directory (the vite project root).
      writeFileSync(
        new URL("./dist/version.json", import.meta.url),
        JSON.stringify({ buildId: BUILD_ID, wasmVersion: WASM_VERSION }, null, 2) + "\n",
      );
      // The licence of a font goes with the font.
      for (const name of ["text-OFL.txt", "mono-OFL.txt"])
        copyFileSync(new URL(`./site/brand/${name}`, import.meta.url), new URL(`./dist/assets/${name}`, import.meta.url));
    },
  };
}

export default defineConfig({
  define: {
    __AITNA_BUILD_ID__: JSON.stringify(BUILD_ID),
  },
  plugins: [versionJsonPlugin(), hostHeadersPlugin(), optionalServiceProbePlugin()],
  server: {
    port: 5199,
    strictPort: true,
    allowedHosts: ["kalliope.zubron-grouse.ts.net"],
    proxy: { "/api": "http://127.0.0.1:5177" },
  },
  // `vite preview` serves the built site under the headers of the deployed site (`hostHeadersPlugin`). The
  // dev server sends none of them: its hot reload needs inline code.
  build: { outDir: "dist", target: "es2022" },
  // The realizer worker (`src/realize-worker.js`) dynamic-`import`s the wasm
  // bindgen module — code-splitting inside the worker bundle — which rollup
  // only supports for the ES output format, not classic/iife workers.
  worker: { format: "es" },
});
