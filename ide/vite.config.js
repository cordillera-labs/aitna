import { defineConfig } from "vite";

// Dev: `pnpm dev` proxies /api to the aitna service (python -m aitna.service).
// Prod: `pnpm build` → dist/, served BY the service via --ui ide/dist (same
// origin, no proxy needed).
export default defineConfig({
  server: {
    port: 5199,
    strictPort: true,
    allowedHosts: ["kalliope.zubron-grouse.ts.net"],
    proxy: { "/api": "http://127.0.0.1:5177" },
  },
  build: { outDir: "dist", target: "es2022" },
  // The realizer worker (`src/realize-worker.js`) dynamic-`import`s the wasm
  // bindgen module — code-splitting inside the worker bundle — which rollup
  // only supports for the ES output format, not classic/iife workers.
  worker: { format: "es" },
});
