<!-- SPDX-License-Identifier: AGPL-3.0-only
     Copyright 2026 Dustin Douglas -->

# Proxenos control-plane app

The desktop control plane for a Proxenos node (v1.0/phase-8): a Tauri 2
shell whose Rust core (`src-tauri/`, the `proxenos-app` workspace member)
speaks the daemon's IPC frame protocol, and whose frontend (`src/`,
Svelte 5 runes + TypeScript + Vite) renders panes over typed commands.
macOS-only in v1.0; the Linux fast-follow flips the cfg gates in
`src-tauri/Cargo.toml`.

The app is an ordinary daemon client: socket discovery via the state
dir's `socket-path` file, one long-lived session, every consequential
operation capability-gated daemon-side. It carries no authority of its
own, and no daemon code path knows the app is the caller (Principle 17).

## Layout

- `src-tauri/src/types.rs` — command DTOs, the **single source of truth**
  for frontend types. `#[derive(TS)]` (ts-rs) exports them to
  `src/lib/bindings/*.ts` via `cargo test -p proxenos-app --lib`; the
  generated files are committed and CI fails on drift.
- `src-tauri/src/daemon.rs` — the session commands, thin wrappers over
  `proxenos-ipc::Connection`; sibling modules (`pools`, `routing`,
  `credentials`, `recipes`, `jobs`, `audit`, `attach`) carry their
  panes' commands over the same session. `attach.rs` is the exception
  by design: each terminal rides its **own** connection + session (the
  tag-91 mode switch consumes one per attach) with a self-minted
  `SandboxExec`, and streams PTY bytes over a raw-payload Tauri
  channel.
- `src/lib/ipc.ts` — typed invoke wrappers; the only file that names
  command strings.
- `src/App.svelte` — the shell: sidebar nav + panes. All five launch
  surfaces are live (8.3–8.5); the Terminal pane stays mounted across
  pane switches (a switch must never hang up a PTY).

## Conventions (pinned — see CLAUDE.md "App frontend")

- Svelte 5 **runes only**: no stores, no `$:`, no legacy reactivity.
- Bun (pinned in `.bun-version`) is package manager + script runner
  only; Vite is the bundler; nothing shipped executes under Bun.
- Tauri hardening: pinned CSP, no remote content, permissions
  `core:default` + `dialog:default` (the v1.0/8.5 folder-picker
  plugin) only. `bundle.active` stays false until v1.0/8.6
  (distribution).

## Dev loop

```sh
cd app
bun install           # deps (bun.lock committed)
bun run dev           # vite dev server on :5173
cargo run -p proxenos-app   # in another shell: the app, attaching to the dev server
```

Checks (all run in CI's `app` job):

```sh
bun audit                          # dependency advisories
cargo test -p proxenos-app --lib   # ts-rs codegen (+ unit tests); regenerate bindings
bun run check                      # svelte-check + tsc
bun run build                      # production bundle -> dist/
```

The branding mark (the symbolon — a split token whose halves key
together) is inlined in `src/lib/Symbolon.svelte` and copied to
`public/favicon.svg` + `src-tauri/icons/icon.png`; the working branding
sources live outside the repo until the lockup settles.
