#!/usr/bin/env bash
# Build command for Cloudflare's Git builds (Workers Builds), whose build machine has no
# Rust: installs Rust with the WebAssembly target and wasm-bindgen (the version in
# Cargo.lock), then builds the site into dist/ with build.sh.
# In the Cloudflare dashboard: Build command `./cloudflare-build.sh`,
# deploy command `npx wrangler deploy`.
set -euo pipefail
cd "$(dirname "$0")"

if ! command -v cargo >/dev/null; then
  curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs |
    sh -s -- -y --profile minimal --default-toolchain stable
fi
# shellcheck disable=SC1091
[ -f "$HOME/.cargo/env" ] && . "$HOME/.cargo/env"
rustup target add wasm32-unknown-unknown

version=$(grep -A1 '^name = "wasm-bindgen"$' Cargo.lock | sed -n 's/^version = "\(.*\)"/\1/p')
if ! wasm-bindgen --version 2>/dev/null | grep -q "$version"; then
  name="wasm-bindgen-$version-x86_64-unknown-linux-musl"
  url="https://github.com/wasm-bindgen/wasm-bindgen/releases/download/$version/$name.tar.gz"
  mkdir -p "$HOME/.cargo/bin"
  if curl -sSfL "$url" | tar -xz -C /tmp; then
    cp "/tmp/$name/wasm-bindgen" "$HOME/.cargo/bin/"
  else
    cargo install wasm-bindgen-cli --version "$version" --locked
  fi
fi

./build.sh
