/**
 * Suppress the *expected* Vite ECONNREFUSED log when the optional Python
 * service is absent. Aitna's browser/WASM IDE works without that service.
 *
 * The IDE probes GET /api/files at startup to discover the optional backend;
 * routing that one endpoint through Vite's unconditional proxy otherwise
 * produces a scary stack trace on every IDE reload. Other /api endpoints
 * keep using Vite's real proxy and retain its normal error reporting.
 *
 * Forward the actual service response when it exists. No synthetic 200s:
 * the IDE must not think a missing or broken service is available.
 */
export function optionalServiceProbeMiddleware(
  target = "http://127.0.0.1:5177",
  fetchUpstream = fetch,
) {
  return async (req, res, next) => {
    if (req.method !== "GET" || !req.url
      || new URL(req.url, "http://localhost").pathname !== "/api/files") {
      next();
      return;
    }
    try {
      const endpoint = new URL(req.url, target);
      const response = await fetchUpstream(endpoint, {
        method: "GET", signal: AbortSignal.timeout(1500),
      });
      const data = Buffer.from(await response.arrayBuffer());
      res.statusCode = response.status;
      res.setHeader("Content-Type",
        response.headers.get("content-type") || "application/json; charset=utf-8");
      res.setHeader("Cache-Control", "no-store");
      res.end(data);
    } catch {
      // Expected absent backend: a quiet, non-OK response; no terminal spam.
      // This is a probe, not an actual compile/export failure.
      res.statusCode = 503;
      res.setHeader("Content-Type", "application/json; charset=utf-8");
      res.setHeader("Cache-Control", "no-store");
      res.end('{"error":"optional Aitna service unavailable"}');
    }
  };
}

export function optionalServiceProbePlugin() {
  return {
    name: "aitna-optional-service-probe",
    apply: "serve",
    configureServer(server) {
      // configureServer's pre-middleware runs BEFORE the normal /api proxy.
      server.middlewares.use(optionalServiceProbeMiddleware());
    },
  };
}
