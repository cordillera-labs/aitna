import assert from "node:assert/strict";
import test from "node:test";
import { optionalServiceProbeMiddleware, optionalServiceProbePlugin }
  from "../../tools/optional-service-probe.mjs";

function request(method, url) {
  const result = { statusCode: 200, headers: {}, body: null };
  const res = {
    set statusCode(value) { result.statusCode = value; },
    get statusCode() { return result.statusCode; },
    setHeader(key, value) { result.headers[key.toLowerCase()] = value; },
    end(body) { result.body = body; },
  };
  return { req: { method, url }, res, result };
}

test("missing optional Python backend is a quiet non-OK probe, not a proxy failure", async () => {
  const { req, res, result } = request("GET", "/api/files");
  let advanced = false;
  const handler = optionalServiceProbeMiddleware("http://127.0.0.1:5177",
    async () => { throw Object.assign(new Error("connect ECONNREFUSED"), { code: "ECONNREFUSED" }); });
  await handler(req, res, () => { advanced = true; });
  assert.equal(advanced, false, "must not send known-offline probe to Vite's noisy proxy");
  assert.equal(result.statusCode, 503);
  assert.equal(result.headers["cache-control"], "no-store");
  assert.match(String(result.body), /optional Aitna service unavailable/);
});

test("healthy backend retains its actual /api/files response and query string", async () => {
  const { req, res, result } = request("GET", "/api/files?detail=1");
  let forwarded;
  await optionalServiceProbeMiddleware("http://127.0.0.1:5177",
    async (url, options) => {
      forwarded = { url: String(url), method: options.method };
      return new Response(JSON.stringify({ files: ["test.aitna"] }), {
        status: 200, headers: { "content-type": "application/json" },
      });
    })(req, res, () => { throw new Error("must not fall through"); });
  assert.deepEqual(forwarded, {
    url: "http://127.0.0.1:5177/api/files?detail=1", method: "GET",
  });
  assert.equal(result.statusCode, 200);
  assert.deepEqual(JSON.parse(Buffer.from(result.body).toString()), {
    files: ["test.aitna"],
  });
});

test("real backend errors do not get disguised as a healthy connection", async () => {
  const { req, res, result } = request("GET", "/api/files");
  await optionalServiceProbeMiddleware(undefined,
    async () => new Response('{"error":"not ready"}', {
      status: 500, headers: { "content-type": "application/json" },
    }))(req, res, () => { throw new Error("must not fall through"); });
  assert.equal(result.statusCode, 500);
  assert.deepEqual(JSON.parse(Buffer.from(result.body).toString()), {
    error: "not ready",
  });
});

test("only the optional GET /api/files check is handled; real API calls retain Vite proxy", async () => {
  const handler = optionalServiceProbeMiddleware(undefined, async () => {
    throw new Error("should not contact backend");
  });
  for (const [method, url] of [
    ["POST", "/api/files"],
    ["GET", "/api/glb"],
    ["GET", "/api/file"],
    ["GET", "/something-else"],
  ]) {
    const { req, res, result } = request(method, url);
    let calls = 0;
    await handler(req, res, () => { calls++; });
    assert.equal(calls, 1, `${method} ${url} must fall through`);
    assert.equal(result.body, null);
  }
  assert.equal(optionalServiceProbePlugin().apply, "serve");
});
