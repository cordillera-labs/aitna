import { defineConfig } from "vite";

// Dev: `pnpm dev` proxies /api to the aitna service (python -m aitna.service).
// Prod: `pnpm build` → dist/, served BY the service via --ui ide/dist (same
// origin, no proxy needed).
export default defineConfig({
  server: {
    port: 5199,
    strictPort: true,
    proxy: { "/api": "http://127.0.0.1:8093" },
  },
  build: { outDir: "dist", target: "es2022" },
});
