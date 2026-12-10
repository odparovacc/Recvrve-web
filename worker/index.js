// The Worker serving the browser version of Recvrve: the built app from ./dist (as static
// assets) and one small API route, a pass-through to OP.GG's public statistics server for
// the counter data update (browsers only let a page talk to servers that allow it).

const OPGG = "https://mcp-api.op.gg/mcp";
const MAX_BODY = 16 * 1024;

async function opgg(request, env) {
  if (request.method !== "POST") return new Response("POST only.", { status: 405 });
  // Only the app's own pages: browsers always send their page's origin with a POST, so a
  // request without it (a script, a bot) or from another site is refused. That keeps the
  // route from being an open relay to OP.GG on this Worker's quota.
  const origin = request.headers.get("Origin");
  if (origin !== new URL(request.url).origin) {
    return new Response("Forbidden.", { status: 403 });
  }
  // And a ceiling per address: a counter update makes a few hundred requests over a minute
  // or two, far under it.
  if (env.OPGG_LIMIT) {
    const key = request.headers.get("CF-Connecting-IP") ?? "unknown";
    const { success } = await env.OPGG_LIMIT.limit({ key });
    if (!success) return new Response("Too many requests.", { status: 429 });
  }
  const body = await request.text();
  if (body.length > MAX_BODY) return new Response("Too large.", { status: 413 });
  const headers = {
    "Content-Type": "application/json",
    Accept: "application/json, text/event-stream",
  };
  const session = request.headers.get("Mcp-Session-Id");
  if (session && session.length <= 200) headers["Mcp-Session-Id"] = session;
  let upstream;
  try {
    upstream = await fetch(OPGG, { method: "POST", headers, body, redirect: "manual" });
  } catch {
    return new Response("OP.GG could not be reached.", { status: 502 });
  }
  const out = new Headers({
    "Content-Type": upstream.headers.get("Content-Type") ?? "application/json",
    "Cache-Control": "no-store",
  });
  const id = upstream.headers.get("Mcp-Session-Id");
  if (id) out.set("Mcp-Session-Id", id);
  return new Response(upstream.body, { status: upstream.status, headers: out });
}

// Phones get the touch layout at the mobile address (m.<domain>; the app picks its layout
// from the address). Opening the desktop address on a phone redirects there, unless the
// person chose the desktop site ("Desktop site" in the app sends ?desktop=1, remembered in
// a cookie for the whole domain); opening the mobile address forgets that choice.
const PHONE = /Mobi|Android|iPhone|iPod/i;
const CHOICE = "recvrve_site";

function domainOf(host) {
  return host.replace(/^(browser|m)\./, "");
}

function cookie(host, value, maxAge) {
  return `${CHOICE}=${value}; Domain=${domainOf(host)}; Path=/; Max-Age=${maxAge}; Secure; SameSite=Lax`;
}

async function page(request, env, url) {
  const host = url.hostname;
  const isPage = request.method === "GET" && (url.pathname === "/" || url.pathname === "/index.html");
  if (!isPage) return env.ASSETS.fetch(request);
  const chosen = (request.headers.get("Cookie") ?? "").split(/;\s*/).includes(`${CHOICE}=desktop`);
  if (host.startsWith("browser.")) {
    if (url.searchParams.get("desktop") === "1") {
      const response = new Response((await env.ASSETS.fetch(request)).body, {
        headers: { "Content-Type": "text/html; charset=utf-8", "Cache-Control": "no-cache" },
      });
      response.headers.append("Set-Cookie", cookie(host, "desktop", 60 * 60 * 24 * 365));
      return response;
    }
    if (!chosen && PHONE.test(request.headers.get("User-Agent") ?? "")) {
      const to = new URL(url);
      to.hostname = "m." + domainOf(host);
      return Response.redirect(to.toString(), 302);
    }
  } else if (host.startsWith("m.") && chosen) {
    const response = new Response((await env.ASSETS.fetch(request)).body, {
      headers: { "Content-Type": "text/html; charset=utf-8", "Cache-Control": "no-cache" },
    });
    response.headers.append("Set-Cookie", cookie(host, "", 0));
    return response;
  }
  return env.ASSETS.fetch(request);
}

export default {
  async fetch(request, env) {
    const url = new URL(request.url);
    if (url.pathname === "/api/opgg-mcp" || url.pathname.endsWith("/api/opgg-mcp")) {
      return opgg(request, env);
    }
    return page(request, env, url);
  },
};
