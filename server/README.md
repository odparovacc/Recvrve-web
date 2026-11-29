# Recvrve versus server

The server behind Recvrve's versus mode: a Cloudflare Worker with one Durable Object per
room. It creates rooms, runs the draft (whose turn, what is legal, timers, takebacks,
roles, fearless series) and relays the state to both players and any spectators. The
protocol is in [`../protocol/PROTOCOL.md`](../protocol/PROTOCOL.md).

| File | What |
|---|---|
| `src/draft.ts` | The draft rules: plain functions on the room's state, no I/O |
| `src/room.ts` | The `Room` Durable Object: sockets, seats, storage, alarms, limits |
| `src/index.ts` | The Worker: room creation, WebSocket routing, link landing pages |
| `src/secrets.ts` | Random ids, keys and tokens; SHA-256 |
| `test/draft.test.ts` | Rules tests (`npm test`, no server needed) |
| `test/e2e.test.ts` | End-to-end tests against a running server (`npm run e2e`) |

## Develop

Node 22.18 or later (it runs the TypeScript tests as they are).

```sh
cd server
npm install
npm test            # the rules
npx tsc --noEmit    # type check
npm run dev         # local server on http://127.0.0.1:8787 (wrangler dev --env local)
npm run e2e         # in another terminal, while `npm run dev` runs
```

`--env local` is the same Worker with high rate limits, since the end-to-end tests create
many rooms. To point the app at the local server, set the versus server to
`http://127.0.0.1:8787` in the app's Versus window (under the server field).

## Deploy to versus.recvrve.online

This copy is the browser version's server: the Worker `recvrve-web-versus` on its own
subdomain, apart from the desktop app's server (`recvrve-versus` on `odparova.cc`).

1. The `recvrve.online` zone must be on Cloudflare (its DNS managed there), in the account
   you deploy with, and no DNS record may exist for `versus` yet: Cloudflare makes it
   (and the certificate) on the first deploy.
2. `npx wrangler login` once, then `npx wrangler deploy --env=""` from this folder (or
   `../cloudflare-deploy.sh`, which deploys the web app too).
3. Check: `curl https://versus.recvrve.online/v1/health` prints `ok`.

Durable Objects use the SQLite storage backend (`new_sqlite_classes`), which works on
the free plan; check Cloudflare's current limits and pricing for your account. Rate
limits (rooms created and connections per address per minute) are set in
`wrangler.jsonc`.

When champions are added to the app, `protocol/champions.json` changes (the app's tests
fail until it does); redeploy the server so it accepts them.

## Security notes

- The server is the only authority on the draft; clients' requests are checked against
  the rules and the sender's seat, never trusted.
- Seat tokens, join keys and watch keys are random (128 / 80 / 80 bits), stored only as
  SHA-256, and never sent to anyone but their owner. Join keys work once.
- Every message is size-limited (2 KiB), parsed strictly (unknown fields or types close
  the connection) and rate-limited per connection; rooms cap players, spectators and
  sockets, and end 6 hours after their last activity.
- Hovers are never relayed, and roles stay hidden until both players have sent theirs.
- The landing pages only echo codes that match the link pattern, under a strict
  Content-Security-Policy.
