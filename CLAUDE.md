# Working on Recvrve (browser version)

## Workflow

- Work on the branch `claude/inspiring-johnson-bhbefa`. `main` is what Cloudflare deploys
  to browser.recvrve.online.
- **When a change is finished, push it and open a pull request from the working branch
  into `main`** (every time, without asking). Describe what changed and how it was tested.
  The owner merges it, which deploys it.
- After a pull request is merged, bring the branch up to date with `main` by
  fast-forwarding (`git merge --ff-only origin/main`) before the next change. Don't
  force-push.
- The owner may ask to bump the version: it's `version` in `Cargo.toml`, the app's own
  entry in `Cargo.lock`, and two lines in `README.md` ("Current version" and the example
  window title). Other version strings in the repository are third-party libraries.

## This repository vs the desktop app

This is a port of the desktop app [Recvrve-drafting-tool](https://github.com/odparovacc/Recvrve-drafting-tool)
(Dioxus desktop) to the browser (Dioxus web, WebAssembly). It now has features and fixes
of its own (e.g. follow mode's Other picks, Shift + arrow moves, overlay scrollbars), so
it deliberately differs from the desktop app. When porting new desktop commits, merge
them three-way (the desktop history can be fetched as a remote) so the web-only changes
stay, and leave out desktop-only parts (the auto-updater, the installer).

Phones get a touch layout (`src/ui/mobile.rs`) at the mobile address `m.<domain>` (or
`?mobile=1`); the Worker (`worker/index.js`) redirects phones there. Its buttons run the
same actions as the shortcuts (`Act::key`); keep it working when changing panels the
mobile screens reuse (the champion grid, the graph panel, popups).

Browser stand-ins for the operating system (see the README's "How the port works"):
`src/vfs.rs` (files in IndexedDB; writes to `/files/` are downloads), `src/dialog.rs`
(file pickers), `src/web.rs` (timers, fetch, background work), the WebSocket in
`src/versus/net.rs`.

## Building and checking

- `cargo build --target wasm32-unknown-unknown` to compile; `./build.sh` (release) or
  `./build.sh debug` builds the site into `dist/`. Cloudflare runs `./cloudflare-build.sh`
  then `./cloudflare-deploy.sh` (the web app, then the versus server in `server/`).
- A debug build's wasm is too large for `wrangler dev`; serve `dist/` with
  `python3 -m http.server` to try a debug build in a browser (Playwright is installed).
- `cargo test` doesn't build as a whole: some desktop-only tests (autosave file locks,
  desktop config seeding, the blocking OP.GG download, `ICON_DIR_NAME` in
  `export/icons.rs`) no longer compile. To run other tests natively, set those aside
  temporarily without committing it.
- The versus server: `cd server && npm test` and `npx tsc --noEmit`.
