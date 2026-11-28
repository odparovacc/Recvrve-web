#!/usr/bin/env bash
# Builds the browser version into ./dist: the app (WebAssembly), the page and the files it
# serves (champion icons, the font, the app icon). Needs Rust with the wasm32 target and
# wasm-bindgen-cli at the version in Cargo.lock (see README.md).
set -euo pipefail
cd "$(dirname "$0")"

profile="${1:-release}"
if [ "$profile" = "release" ]; then
  cargo build --release --target wasm32-unknown-unknown
else
  cargo build --target wasm32-unknown-unknown
fi

rm -rf dist
mkdir -p dist/champ/fonts
wasm-bindgen --target web --no-typescript --out-dir dist/pkg \
  "target/wasm32-unknown-unknown/$profile/draftree.wasm"
if [ "$profile" = "release" ] && command -v wasm-opt >/dev/null; then
  wasm-opt -O2 --enable-bulk-memory --enable-nontrapping-float-to-int \
    dist/pkg/draftree_bg.wasm -o dist/pkg/draftree_bg.wasm
fi

cp web/index.html dist/
cp assets/icon/recvrve.svg assets/icon/recvrve-256.png dist/
cp champion_icons/*.png dist/champ/
cp assets/fonts/LexendDeca-Variable.ttf dist/champ/fonts/LexendDeca.ttf
cp LICENSE THIRD-PARTY-NOTICES.txt dist/
# Cache rules for Cloudflare's static assets.
cat > dist/_headers <<'HEADERS'
/champ/*
  Cache-Control: public, max-age=604800
/pkg/*
  Cache-Control: no-cache
/
  Cache-Control: no-cache
HEADERS
echo "Built into dist/ ($(du -sh dist | cut -f1))"
