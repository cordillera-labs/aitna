// The headers of `public/_headers`, for `vite preview` and the tests: the built site then runs under the headers of the
// deployed site. One source, no copy. The rules are those of Cloudflare Pages: each rule whose path matches applies,
// a `*` stands for any text, and two values of one header are joined with a comma. For a policy, a comma
// means that BOTH policies apply, so a second one can only forbid more.
import { readFileSync } from "node:fs";

const SOURCE = new URL("../public/_headers", import.meta.url);

/** The rules in their order: `{ path, headers: [[name, value], …] }`. */
export function headerRules(text = readFileSync(SOURCE, "utf8")) {
  const rules = [];
  for (const line of text.split("\n")) {
    if (!line.trim() || line.startsWith("#")) continue;
    if (!/^\s/.test(line)) { rules.push({ path: line.trim(), headers: [] }); continue; }
    const colon = line.indexOf(":");
    rules.at(-1).headers.push([line.slice(0, colon).trim(), line.slice(colon + 1).trim()]);
  }
  return rules;
}

const matches = (rule, path) => new RegExp(`^${rule.split("*").map((s) => s.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")).join(".*")}$`).test(path);

/** The headers of a response for `path`. */
export function headersFor(path, text) {
  const headers = {};
  for (const rule of headerRules(text)) {
    if (!matches(rule.path, path)) continue;
    for (const [name, value] of rule.headers) headers[name] = name in headers ? `${headers[name]}, ${value}` : value;
  }
  return headers;
}

/** The headers of each page: the `/*` rule. */
export const pageHeaders = (text) => headersFor("/any-page", text);

/** `vite preview` sends them. Its own option has one set of headers for all files. */
export function hostHeadersPlugin() {
  return {
    name: "aitna-host-headers",
    configurePreviewServer(server) {
      server.middlewares.use((req, res, next) => {
        const { pathname } = new URL(req.url, "http://localhost");
        for (const [name, value] of Object.entries(headersFor(pathname))) res.setHeader(name, value);
        next();
      });
    },
  };
}
