// The headers that `public/_headers` gives to every response (its `/*` block), so
// that `vite preview` serves what the deployed site serves. One source, no copy.
import { readFileSync } from "node:fs";

export function pageHeaders(text = readFileSync(new URL("../public/_headers", import.meta.url), "utf8")) {
  const headers = {};
  let path = null;
  for (const line of text.split("\n")) {
    if (!line.trim() || line.startsWith("#")) continue;
    if (!/^\s/.test(line)) { path = line.trim(); continue; }
    if (path !== "/*") continue;
    const colon = line.indexOf(":");
    headers[line.slice(0, colon).trim()] = line.slice(colon + 1).trim();
  }
  return headers;
}
