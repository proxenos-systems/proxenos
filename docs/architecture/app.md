<!-- SPDX-License-Identifier: AGPL-3.0-only
     Copyright 2026 Proxenos Systems PBC -->

# Control-plane app (v1.0/phase-8)

The operator's desktop control plane: a **Tauri 2** app whose Rust core
(`app/src-tauri/`, the `proxenos-app` workspace member) speaks the
daemon's IPC frame protocol, and whose frontend (`app/src/`, **Svelte 5
runes** + TypeScript + Vite) renders the launch surfaces. macOS-only at
v1.0/8.x; the Linux fast-follow landed at v1.0/phase-10 as the AppImage.
The runtime half is gated by the `desktop` cargo feature — OFF by default,
so the workspace gate builds only the cross-platform DTO half and the
ts-rs codegen check needs none of the system deps. The stack decision (a
recorded deviation from the sketch's SwiftUI line) and the five surfaces are
[`phase-8-design-notes.md`](../prds/v1.0/phase-8-design-notes.md)
decisions 2 and 5; this deep-dive is the as-built.

## The one-client rule

**The wire protocol has exactly one client implementation — the Rust
crates.** The Tauri core reuses `proxenos-ipc` (codec, handshake,
discovery, error mapping) wholesale; the frontend never speaks frames. It
calls typed Tauri **commands**, and the command DTOs are **codegen'd**:
`app/src-tauri/src/types.rs` carries `#[derive(TS)]` (ts-rs) structs,
`cargo test -p proxenos-app --lib` regenerates `app/src/lib/bindings/`,
and CI fails on a dirty diff (the drift check). `app/src/lib/ipc.ts` is
the only file that names command strings. So Rust↔TS drift is a build
error, not a runtime surprise (the discriminant-lockstep discipline
extended across the language boundary).

The app carries **no authority of its own**, and no daemon code path
knows the app is the caller (Principle 17): it's an ordinary IPC client
that opens one owner session and capability-discovers like any other. The
UI shell is replaceable by construction — everything rides the daemon IPC
boundary, so a future native shell is additive, not a rewrite.

## The two halves

`types.rs` is **cross-platform** (the DTOs + their ts-rs export tests
build on plain Linux CI with none of the macOS deps — that's where the
drift check runs). Everything else in the Rust core is behind the
**`desktop` cargo feature** (OFF by default; macOS at 8.x, Linux from
phase-10): `daemon.rs` (the session) and its sibling command modules —
`pools`, `routing`, `credentials`, `recipes`, `jobs`, `audit`,
`onboarding`, `settings`, `launchd`, `attach`, `fleet` (byzantion/6.2),
and `grants` (gortyn/1.1). `attach.rs` is the deliberate
exception to the one-session rule: each terminal rides its **own**
connection + session (the tag-91 mode switch consumes one per attach)
with a self-minted `SandboxExec`, streaming PTY bytes over a raw-payload
Tauri channel (benched ~4.7× over base64 events).

Frontend conventions (pinned in [CLAUDE.md](../../CLAUDE.md) "App
frontend"): **Svelte 5 runes only** (no stores, no `$:`, no legacy
reactivity), `svelte-check` in the gate, **Bun** as package-manager +
script-runner only (Vite is the bundler; nothing shipped runs under Bun).
Operator UI preferences (the state-dir override, the auto-refresh
cadence) live client-side in `settings.svelte.ts` (localStorage) — the
daemon never reads them.

## The launch surfaces (decision 5)

- **Onboarding** (the Setup page) — starts the daemon at a press, looks
  for model servers at the usual addresses or a typed one and offers to
  add them (never starts/configures one), configure-or-skip a hosted
  provider with a box that lets the built-in recipes' route use it, the
  hand-off to the built-in recipes, the coexistence framing. The
  under-10-minutes goal is acceptance #8.
- **Pools / backends** — reachability/version/residency/class/throughput/
  last-probed; calibrate as an async job (the consequence dialog); the
  recent-`route.decided` feed (the audit-browser down-payment);
  deep-links out per tenet 1; the Memory loaded-set list/map.
- **Routing** — daemon-default preset (displayed, never set), the alias
  editor (CRUD over the existing tags), and the dry-run **explain view**
  (target + flags → ranked chain with per-candidate factor breakdowns —
  the policy live-preview; no new daemon surface).
- **Credentials** — enroll/rotate/revoke + the four-kind audit-join usage
  view, with the `sk-ant-oat` refusal surfaced kindly (the
  subscription-mount-pattern pointer).
- **Recipes + terminal** — the full-descriptor editor (edit/disable =
  remove+register with a compensating restore — the no-update-RPC
  mechanics), async launch on the job layer, sandbox status via the
  `recipe.launched` join, and the **xterm.js terminal** on the PTY frames
  — the one-click "Claude Code in a sandbox, attached" flow.
- **Settings** — connection/state-dir override + reconnect, the
  auto-refresh cadence, launch-at-login, software updates, and app/daemon
  facts (with a version-skew callout).

Two read-only surfaces were added after the launch five, each an ordinary
IPC client of one read and neither adding any authority:

- **Fleet** (byzantion/6.2, over tag 98) — this seat's own mesh picture:
  epoch and membership, peer presence with reason/RTT/path, the relay
  ceiling, and coordinator serving. The 6.3 relay-selection editor later
  made it the app's one config write surface.
- **Grants** (gortyn/1.1, over tag 99) — the factor-signed grant plane:
  posture, seat identity, the installed set's freshness and scope, and
  every verified record in signed order with its binding **decoded**
  using the enforcement codecs. It is an inventory of what is INSTALLED
  (a fleet-wide set carries other seats' records) rather than a list of
  what authorizes this seat, and it does not poll — see the invariants
  file for the four rules that shape it.

## The daemon-side primitives the app rides

Two daemon capabilities landed in phase-8 for the app, and nothing else
in dispatch assumes the app is the caller:

- **PTY attach (8.1)** — `openpty` + a `tty` exec mode, the control
  frames 13–16, and tag 91: an attach request answered once, then the
  connection **mode-switches** into a raw bidirectional PTY pipe. It adds
  **no new authority** — tag 91 gates exactly like exec (`SandboxExec`
  name patterns + owner opacity, refusals before the switch); the
  post-switch frames carry only terminal bytes/resizes. Deep mechanics:
  [`sandboxing.md`](sandboxing.md) / the invariants.
- **Async jobs (8.2)** — a session-scoped, in-memory `JobRegistry`; IPC
  92–95; `recipe_launch` + `calibrate_pool` gained submit doors whose
  sync forms delegate through the same internals ("one implementation,
  two doors"). **No new audit kinds, no new authority** — the wrapped
  operations' gates and audit are unchanged ([`future/0018`](../future/0018-async-long-rpc-status.md)
  resolved). Jobs don't survive daemon restart and drop at session close
  — recorded.

## Distribution (8.6)

The app ships as a signed **DMG** with `proxd` bundled inside as a Tauri
`externalBin` sidecar (`Contents/MacOS/proxd`). The build is
[`scripts/build-app-dmg-macos.sh`](../../scripts/build-app-dmg-macos.sh):
it builds `proxd` (release, embedding the real AVF guest image) and bundles
the `.app`. At its end
[`scripts/sign-app-dmg-macos.sh`](../../scripts/sign-app-dmg-macos.sh),
which `release.yml` runs in a job of its own, makes the DMG and signs
**inside-out** — the milestone's known papercut, because
`codesign --deep` does **not** propagate a nested binary's
entitlements, so `proxd` is signed first with its
`com.apple.security.virtualization` entitlement and the app wrapper
re-sealed over it. `SIGN_IDENTITY` defaults to ad-hoc (the local proof
DMG); `NOTARIZE=1` + a real Developer ID identity notarize+staple the
`.app` and the DMG (the offline-Gatekeeper path). `externalBin` is
injected at **bundle** time (`--config`), not the committed
`tauri.conf.json`, because `tauri-build` validates the sidecar path at
*compile* time — keeping it out lets `cargo build`/CI compile the app
without the (gitignored, build-only) sidecar.

- **Launchd helper.** The bundled `proxd` runs at login as a per-user
  **LaunchAgent**, registered from the Settings toggle via `launchctl`
  (not SMAppService — that would need `objc2` `unsafe`, outside the
  allow-list, and a Developer-ID signature to register; `launchctl` is
  plain-safe and works under the ad-hoc DMG). The plist runs a **bare**
  `proxd`; its launch settings come from the daemon's
  `<state_dir>/config.toml`, except the log file, which the plist names in
  `PROXENOS_LOG_FILE`.
- **`config.toml`.** The daemon reads launch defaults (`http_listen`,
  `http_listen_require_key`, `pool_probe_interval_secs`, `route_policy`,
  `log_level`, `backend`) from `<state_dir>/config.toml` with precedence **flag
  ▸ env ▸ file ▸ default** — so the dev loop (flags + `PROXENOS_*` env) is
  byte-for-byte unchanged, and the signed plist needs no hardcoded flags.
  Enabling launch-at-login writes a default `config.toml` (endpoint on) when
  none exists. Under the file stands the join's own `join.toml`, for the mesh
  alone; the two are the only sanctioned daemon-behaviour additions outside
  8.1/8.2 (design-notes decision 6); kinds stay 43.
- **Codesign self-probe.** The daemon's startup advisory is now gated on a
  real `codesign --verify -R="anchor apple generic"` self-check — a
  Developer ID build (stable Apple-anchored designated requirement, so the
  keychain ACL persists across rebuilds) stays quiet; only unsigned/ad-hoc
  builds get the advisory.
- **Updater.** `tauri-plugin-updater` + `tauri-plugin-process`: download +
  signature-verify in the Rust core (the CSP stays no-remote-content),
  then relaunch. The running daemon stays the old one until it is started
  again, which Settings offers as a refresh. Endpoint
  is GitHub Releases `latest.json` (zero-infra); the public key is pinned
  in the app. Keygen, the `plugins.updater` config block, the
  manifest, and the end-to-end are in
  [`docs/build/updater.md`](../build/updater.md).
- **CI + acceptance.** [`release.yml`](../../.github/workflows/release.yml)
  is the tag-driven pipeline (Linux builds the guest image → artifact →
  macOS builds the app with the real image → artifact → a second macOS job
  signs+notarizes it; ci.yml's empty-image hatch is never used here). The
  clean-machine acceptance (#7) runs on a Tart VM —
  [`docs/build/clean-machine-acceptance.md`](../build/clean-machine-acceptance.md).
- **Homebrew Cask** is the secondary channel, pending-public
  ([`packaging/homebrew/`](../../packaging/homebrew/)). **No Mac App
  Store** — the launchd helper rules it out (recorded).

## The oMLX relationship (decision 1 — four tenets)

The app implements the tenets reviewers protect: **never manage the
engine** (deep-link "Manage in oMLX"; the only engine touch is
`pool calibrate` driving oMLX's own bench); **the launch surface is the
recipe surface** (sandboxed, policy-bounded, audited — never a host-level
launcher farm); **routing is fleet policy, not a better toggle**; and
**integrate as adjacency** (oMLX is a registered backend; onboarding
detects + offers to register a running instance). The territorial
analysis and the revisit rule are in [`landscape.md`](landscape.md).

## What reviewers protect

- The one-client rule + codegen-or-it-didn't-happen (drift = build error).
- The PTY pipe carries bytes, not policy; attach adds no new authority.
- Jobs add no audit kinds and no authority; kinds stay **43**.
- The four oMLX tenets; zero engine-management UI.
- The updater key is pinned, no remote content in the WebView, the
  lockfile is committed, `bun audit` runs in the scheduled advisories lane.
- The daemon helper ships with the app — one version, one bundle — and
  the app never restarts a running one unasked.
- `config.toml`, and under it the join's own `join.toml`, are the only
  sanctioned daemon-behaviour additions outside 8.1/8.2; the codesign self-probe
  is startup-logging only.
