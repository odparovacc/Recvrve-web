// The Recvrve versus server's Worker: creates rooms, hands WebSockets to their room's
// Durable Object (room.ts) and serves the pages that join and watch links open in a
// browser. See protocol/PROTOCOL.md.

import { cleanName, hasOnlyKeys, parseSettings } from "./draft.ts";
import { type Env as RoomEnv, Room } from "./room.ts";
import { LINK_CODE, ROOM_ID, randomCode, randomHex, sha256 } from "./secrets.ts";

export { Room };

interface RateLimit {
  limit(options: { key: string }): Promise<{ success: boolean }>;
}

interface Env extends RoomEnv {
  /** Rooms created per address (optional: absent in some local setups). */
  CREATE_LIMIT?: RateLimit;
  /** WebSocket connections per address. */
  CONNECT_LIMIT?: RateLimit;
  /** Where links point, e.g. https://odparova.cc (no trailing slash). */
  PUBLIC_ORIGIN?: string;
  /** The browser version of the app, e.g. https://recvrve.example.com/ (optional; several
   *  separated by spaces, e.g. a desktop and a mobile address): link pages offer to open
   *  the first, and their pages may create rooms from another origin. */
  WEB_APP_URL?: string;
}

const MAX_BODY = 2048;

const SECURITY_HEADERS: Record<string, string> = {
  "X-Content-Type-Options": "nosniff",
  "Referrer-Policy": "no-referrer",
  "Cache-Control": "no-store",
};

function json(status: number, body: unknown): Response {
  return new Response(JSON.stringify(body), {
    status,
    headers: { "Content-Type": "application/json", ...SECURITY_HEADERS },
  });
}

function text(status: number, body: string): Response {
  return new Response(body, {
    status,
    headers: { "Content-Type": "text/plain; charset=utf-8", ...SECURITY_HEADERS },
  });
}

async function limited(limit: RateLimit | undefined, request: Request): Promise<boolean> {
  if (!limit) return false;
  const key = request.headers.get("CF-Connecting-IP") ?? "unknown";
  const { success } = await limit.limit({ key });
  return !success;
}

/** The body as text, or null when it is larger than `MAX_BODY`. */
async function readBody(request: Request): Promise<string | null> {
  const declared = Number(request.headers.get("Content-Length") ?? "0");
  if (declared > MAX_BODY) return null;
  const reader = request.body?.getReader();
  if (!reader) return "";
  const chunks: Uint8Array[] = [];
  let size = 0;
  for (;;) {
    const { done, value } = await reader.read();
    if (done) break;
    size += value.byteLength;
    if (size > MAX_BODY) {
      await reader.cancel();
      return null;
    }
    chunks.push(value);
  }
  const all = new Uint8Array(size);
  let at = 0;
  for (const c of chunks) {
    all.set(c, at);
    at += c.byteLength;
  }
  return new TextDecoder().decode(all);
}

async function createRoom(request: Request, env: Env): Promise<Response> {
  if (await limited(env.CREATE_LIMIT, request)) {
    return json(429, { error: "Too many rooms from this address; try again in a minute." });
  }
  const body = await readBody(request);
  if (body === null) return json(413, { error: "Request too large." });
  let raw: unknown;
  try {
    raw = JSON.parse(body);
  } catch {
    return json(400, { error: "Not JSON." });
  }
  if (typeof raw !== "object" || raw === null || Array.isArray(raw)) {
    return json(400, { error: "Not a room request." });
  }
  const req = raw as Record<string, unknown>;
  if (!hasOnlyKeys(req, ["v", "settings"], ["name"]) || req.v !== 1) {
    return json(400, { error: "Unsupported request (protocol version 1 only)." });
  }
  const settings = parseSettings(req.settings);
  if ("code" in settings) return json(400, { error: settings.message });
  const name = cleanName(req.name);
  if (name === null) return json(400, { error: "Bad name." });

  const origin = env.PUBLIC_ORIGIN ?? new URL(request.url).origin;
  for (let attempt = 0; attempt < 4; attempt++) {
    const room = randomCode(10);
    const [token, joinKey, watchKey] = [randomHex(16), randomCode(16), randomCode(16)];
    const stub = env.ROOMS.get(env.ROOMS.idFromName(room));
    const created = await stub.init(settings, name, {
      host: await sha256(token),
      guest: null,
      join: await sha256(joinKey),
      watch: await sha256(watchKey),
    });
    if (created) {
      return json(201, {
        v: 1,
        room,
        token,
        join: `${origin}/join/${room}-${joinKey}`,
        watch: `${origin}/watch/${room}-${watchKey}`,
      });
    }
  }
  return json(503, { error: "Could not create a room; try again." });
}

async function connect(request: Request, env: Env, room: string): Promise<Response> {
  if (request.headers.get("Upgrade")?.toLowerCase() !== "websocket") {
    return text(426, "Expected a WebSocket.");
  }
  if (await limited(env.CONNECT_LIMIT, request)) return text(429, "Too many connections.");
  return env.ROOMS.get(env.ROOMS.idFromName(room)).fetch(request);
}

/** The web app's origin, if `request` comes from its pages on another origin. */
function webAppOrigin(request: Request, env: Env): string | null {
  const from = request.headers.get("Origin");
  if (!from) return null;
  return webAppUrls(env).some((u) => new URL(u).origin === from) ? from : null;
}

/** The web app's addresses (WEB_APP_URL may list several, separated by spaces or commas,
 *  e.g. the desktop and the mobile one), those that are plain http(s) URLs. */
function webAppUrls(env: Env): string[] {
  return (env.WEB_APP_URL ?? "")
    .split(/[\s,]+/)
    .filter((s) => s.length > 0)
    .flatMap((s) => {
      try {
        const u = new URL(s);
        return u.protocol === "https:" || u.protocol === "http:" ? [u.href] : [];
      } catch {
        return [];
      }
    });
}

/** `response` with the headers that let the web app's pages read it. */
function allowWebApp(response: Response, origin: string | null): Response {
  if (!origin) return response;
  const r = new Response(response.body, response);
  r.headers.set("Access-Control-Allow-Origin", origin);
  r.headers.set("Vary", "Origin");
  return r;
}

/** The page a join or watch link opens in a browser. `code` is checked against
 *  LINK_CODE, so it holds only letters, digits and one dash. */
function landing(kind: "join" | "watch", code: string, origin: string, webApp?: string): Response {
  const title = kind === "join" ? "Join a Recvrve draft" : "Watch a Recvrve draft";
  const app = `recvrve://${kind}/${code}`;
  const link = `${origin}/${kind}/${code}`;
  const doing = kind === "join" ? "draft against the player who sent it" : "watch the draft";
  const html = `<!doctype html>
<html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1">
<meta name="robots" content="noindex"><title>${title}</title>
<style>
:root { color-scheme: light dark; --bg: #f4f4f6; --fg: #17171c; --muted: #5d5d6a; --panel: #fff; --accent: #2f6fe4; }
@media (prefers-color-scheme: dark) { :root { --bg: #15161b; --fg: #e9e9ef; --muted: #a0a0ad; --panel: #1f2028; --accent: #6b9dff; } }
body { margin: 0; min-height: 100vh; display: grid; place-items: center; background: var(--bg); color: var(--fg); font: 16px/1.5 system-ui, sans-serif; }
main { max-width: 520px; margin: 16px; padding: 28px; border-radius: 12px; background: var(--panel); }
h1 { margin: 0 0 8px; font-size: 22px; } p { color: var(--muted); }
a.button { display: inline-block; margin: 8px 0 16px; padding: 10px 18px; border-radius: 8px; background: var(--accent); color: #fff; text-decoration: none; font-weight: 600; }
code { display: block; padding: 10px; border-radius: 6px; background: var(--bg); overflow-wrap: anywhere; user-select: all; }
</style></head><body><main>
<h1>${title}</h1>
<p>Open this link in Recvrve to ${doing}.</p>
<a class="button" href="${app}">Open in Recvrve</a>${
    webApp ? ` <a class="button" href="${escapeAttr(`${webApp}?link=${encodeURIComponent(app)}`)}">Open in the browser</a>` : ""
  }
<p>If nothing happens, open Recvrve, choose <b>Versus</b> and paste this link:</p>
<code>${link}</code>
</main></body></html>`;
  return new Response(html, {
    headers: {
      "Content-Type": "text/html; charset=utf-8",
      "Content-Security-Policy":
        "default-src 'none'; style-src 'unsafe-inline'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'",
      ...SECURITY_HEADERS,
    },
  });
}

function escapeAttr(s: string): string {
  return s.replace(/&/g, "&amp;").replace(/"/g, "&quot;").replace(/</g, "&lt;");
}

/** The web app's address as configured, if it is a plain http(s) URL. */
/** The web app's address link pages offer: the first listed (phones opening it are sent
 *  to the mobile one by the web app's own Worker). */
function webAppUrl(env: Env): string | undefined {
  return webAppUrls(env)[0];
}

export default {
  async fetch(request: Request, env: Env): Promise<Response> {
    const url = new URL(request.url);
    const path = url.pathname;
    const origin = env.PUBLIC_ORIGIN ?? url.origin;
    if (path === "/v1/rooms") {
      const web = webAppOrigin(request, env);
      if (request.method === "OPTIONS" && web) {
        return new Response(null, {
          status: 204,
          headers: {
            "Access-Control-Allow-Origin": web,
            "Access-Control-Allow-Methods": "POST",
            "Access-Control-Allow-Headers": "Content-Type",
            "Access-Control-Max-Age": "86400",
            Vary: "Origin",
          },
        });
      }
      if (request.method !== "POST") return text(405, "POST only.");
      return allowWebApp(await createRoom(request, env), web);
    }
    if (path === "/v1/health") return allowWebApp(text(200, "ok"), webAppOrigin(request, env));
    const ws = /^\/v1\/rooms\/([^/]+)\/ws$/.exec(path);
    if (ws) {
      if (!ROOM_ID.test(ws[1])) return text(404, "No such room.");
      return connect(request, env, ws[1]);
    }
    const page = /^\/(join|watch)\/([^/]+)$/.exec(path);
    if (page && request.method === "GET" && LINK_CODE.test(page[2])) {
      return landing(page[1] as "join" | "watch", page[2], origin, webAppUrl(env));
    }
    return text(404, "Not found.");
  },
} satisfies ExportedHandler<Env>;
