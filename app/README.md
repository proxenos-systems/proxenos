<!-- SPDX-License-Identifier: AGPL-3.0-only
     Copyright 2026 Proxenos Systems PBC -->

# Proxenos control-plane app

The desktop control plane for a Proxenos node (v1.0/phase-8): a Tauri 2
shell whose Rust core (`src-tauri/`, the `proxenos-app` workspace member)
speaks the daemon's IPC frame protocol, and whose frontend (`src/`,
Svelte 5 runes + TypeScript + Vite) renders panes over typed commands.
macOS at v1.0/8.x, Linux from v1.0/phase-10 (the AppImage). There is no app
for Windows yet, but the Rust half compiles there and its tests run (owed
release-readiness/t13/229). The Rust runtime half is behind the `desktop`
cargo feature, OFF by default, so a plain `--workspace` build compiles only
the cross-platform DTO half.

The app is an ordinary daemon client: socket discovery via the state
dir's `socket-path` file (on Windows the daemon's one pipe name), one
long-lived session, every consequential operation capability-gated
daemon-side. It carries no authority of its own, and no daemon code path
knows the app is the caller (Principle 17).

## Layout

- `src-tauri/src/types.rs` — command DTOs, the **single source of truth**
  for frontend types. `#[derive(TS)]` (ts-rs) exports them to
  `src/lib/bindings/*.ts` via `cargo test -p proxenos-app --lib`; the
  generated files are committed and CI fails on drift.
- `src-tauri/src/daemon.rs` — the session commands, thin wrappers over
  `proxenos-ipc::Connection`; sibling modules (`pools`, `routing`,
  `credentials`, `recipes`, `jobs`, `audit`, `onboarding`, `settings`,
  `launchd`, `attach`, `fleet`, `grants`) carry their panes' commands
  over the same
  session. Two exceptions by design: `attach.rs` — each terminal rides
  its **own** connection + session (the tag-91 mode switch consumes one
  per attach) with a self-minted `SandboxExec`, streaming PTY bytes over
  a raw-payload Tauri channel; and `launchd.rs` — local-only (no daemon
  call): it registers the bundled `proxd` as a per-user LaunchAgent via
  `launchctl` for the Settings launch-at-login toggle (v1.0/8.6).
- `src/lib/ipc.ts` — typed invoke wrappers; the only file that names
  command strings.
- `src/App.svelte` — the shell: sidebar nav + panes. All surfaces are
  live (Setup/onboarding · Status · Sandboxes · Pools · Routing ·
  Fleet · Grants · Credentials · Terminal · Settings; 8.3–8.6, plus the
  read-only Fleet (byzantion/6.2) and Grants (gortyn/1.1) panes); the
  Terminal pane stays mounted across pane switches (a switch must never
  hang up a PTY).

## Conventions (pinned — see CLAUDE.md "App frontend")

- Svelte 5 **runes only**: no stores, no `$:`, no legacy reactivity.
- Bun (pinned in `.bun-version`) is package manager + script runner
  only; Vite is the bundler; nothing shipped executes under Bun.
- Tauri hardening: pinned CSP, no remote content, permissions
  `core:default` + `dialog:default` (8.5 folder picker) +
  `updater:default` + `process:default` (8.6 in-app updates) only.
  `bundle.active` is on (v1.0/8.6).

## Distribution (v1.0/8.6)

The app ships as a signed + notarized macOS **DMG** with `proxd` bundled
inside (a Tauri `externalBin` sidecar) and run as a per-user launchd
login item; in-app updates ride `tauri-plugin-updater` (pinned pubkey,
GitHub Releases manifest). Build it with
[`../scripts/build-app-dmg-macos.sh`](../scripts/build-app-dmg-macos.sh)
(ad-hoc by default; `SIGN_IDENTITY=… NOTARIZE=1` for a real release).
**The do-not-break rules** (inside-out signing, the `config.toml` the
helper reads, the https-only updater endpoint, the real-guest-image
release) are in
[`../docs/architecture/invariants.md`](../docs/architecture/invariants.md)
"Control-plane app + distribution"; the deep-dive is
[`../docs/architecture/app.md`](../docs/architecture/app.md); the
keygen/manifest + clean-machine runbooks are
[`../docs/build/updater.md`](../docs/build/updater.md) and
[`../docs/build/clean-machine-acceptance.md`](../docs/build/clean-machine-acceptance.md).

## Dev loop

```sh
cd app
bun install           # deps (bun.lock committed)
bun run dev           # vite dev server on :5173
# In another shell: the app, attaching to the dev server. `--features
# desktop` is REQUIRED — the runtime half is off by default, so without it
# this builds only the DTO crate and no window appears.
cargo run -p proxenos-app --features desktop
```

Checks. **Only the first three run in CI's `app` job** — it builds default
features, so nothing under `--features desktop` is compiled there (the
macOS `--workspace` gates and `linux-app-check` cover that half):

```sh
cargo test -p proxenos-app --lib   # ts-rs codegen (+ unit tests); regenerate bindings
bun run check                      # svelte-check + tsc
bun run build                      # production bundle -> dist/

# The runtime half — a green workspace gate says NOTHING about these:
cargo clippy -p proxenos-app --features desktop --all-targets -- -D warnings
cargo nextest run -p proxenos-app --features desktop
```

`bun audit` (dependency advisories) runs in the scheduled advisories lane
(`.github/workflows/advisories.yml`), not the `app` job.

The branding mark (the symbolon — a split token whose halves key
together) is inlined in `src/lib/Symbolon.svelte` and copied to
`public/favicon.svg` + `src-tauri/icons/icon.png`; the working branding
sources live outside the repo until the lockup settles. The mark's
functional extension — identity-derived halves whose seam renders gold
kintsugi joinery on a machine-verified binding — is recorded as
[`docs/future/0068`](../docs/future/0068-symbolon-identity-rendering.md).
