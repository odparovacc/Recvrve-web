#!/usr/bin/env bash
# Deploy command for Cloudflare's Git builds: the web app (this folder's wrangler.jsonc),
# then its versus server (server/, at versus.recvrve.online). Run ./cloudflare-build.sh
# (or ./build.sh) first. Works the same from your own computer after `npx wrangler login`.
set -euo pipefail
cd "$(dirname "$0")"

npx wrangler deploy
cd server
npm ci --no-audit --no-fund
# Cloudflare's builds set WRANGLER_CI_OVERRIDE_NAME to the connected Worker (recvrve-web),
# which would put the server in place of the web app: the server keeps its own name.
env -u WRANGLER_CI_OVERRIDE_NAME -u WRANGLER_CI_MATCH_TAG npx wrangler deploy --env=""
