/**
 * Which hosts the page can reach. The server states that in its
 * `Content-Security-Policy` header (`public/_headers` for the hosted editor), and
 * the panel reads the header of its own page. Thus a visitor gets a clear message,
 * and not a bare network error, and there is no second copy of the list. A server
 * that sends no policy refuses no host.
 */

/** The `connect-src` sources of a policy, or `null` when it states none. */
export function connectSources(policy) {
  const directives = String(policy || "").split(";").map((d) => d.trim().split(/\s+/));
  const found = directives.find((d) => d[0] === "connect-src")
    || directives.find((d) => d[0] === "default-src");
  return found ? found.slice(1) : null;
}

/** Does `connect-src` allow a request to `url`, from the page at `selfOrigin`? */
export function canReach(sources, url, selfOrigin) {
  if (!sources) return true;
  let target;
  try {
    target = new URL(url, selfOrigin);
  } catch {
    return false;
  }
  return sources.some((source) => {
    if (source === "'self'") return target.origin === selfOrigin;
    if (source === "*") return /^https?:$/.test(target.protocol);
    const m = /^(https?):\/\/(\*\.)?([^/:]+)(?::(\d+|\*))?/.exec(source);
    if (!m) return false;
    const [, scheme, wildcard, host, port] = m;
    if (target.protocol !== `${scheme}:`) return false;
    if (wildcard ? !target.hostname.endsWith(`.${host}`) : target.hostname !== host) return false;
    // `target.port` is empty for the default port of the scheme.
    return port === "*" || (port || "") === target.port
      || (!target.port && port === (scheme === "https" ? "443" : "80"));
  });
}

export function unreachableMessage(baseUrl) {
  return `This copy of the editor cannot reach \`${baseUrl}\`: its security policy lists the hosts `
    + "that the page can call. These work: **OpenRouter** (many models), `https://api.openai.com/v1`, "
    + "or a model server on your computer at `http://localhost:…` or `http://127.0.0.1:…`. "
    + "To use another host, run the editor yourself and add the host to `ide/public/_headers`.";
}
