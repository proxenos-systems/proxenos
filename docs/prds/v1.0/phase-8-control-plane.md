# PRD: v1.0/phase-8 — Control plane app + distribution

> **Status:** CLOSED — `0.8.0`, v1.0 feature-complete (2026-06-13). 8.1 shipped (AVF-live-proven 2026-06-12;
> the youki PTY live twin live-proven 2026-06-14 on x86_64 — the devbox close-out
> found + fixed a real two-layer PTY-substrate bug, so acceptance #1's
> "both platforms" was false on Linux until then: a missing `/dev/pts` devpts
> mount + a landlock device-ioctl/RW gap; base-image SHA recaptured to the
> PTY-attach baseline),
> 8.2 shipped (async jobs, `future/0018` resolved), 8.3 shipped (the app
> scaffold), 8.4 shipped (status + routing surfaces: the pools/memory/routing
> panes, the Tauri event layer, calibrate-as-job; one additive proto field —
> `ModelFactsProto.size_bytes` — recorded as the acceptance-#10 deviation).
> 8.5 shipped (credentials/recipes/terminal panes; the in-app terminal rides
> one dedicated connection+session per tag-91 attach with a self-minted
> `SandboxExec`; PTY transport benched — raw Tauri channel 150.9 MiB/s vs
> base64 events 32.1 MiB/s, raw shipped; new deps @xterm/* +
> tauri-plugin-dialog).
> **8.6 (onboarding + distribution) — CLOSED.** App surfaces: onboarding
> (detect/register a running oMLX + optional hosted) + the Settings pane.
> Distribution: the daemon `<state_dir>/config.toml` launch defaults (flag ▸
> env ▸ file ▸ default — the sanctioned daemon change of decision 6); the
> bundle + proxd externalBin sidecar + inside-out-signing
> `build-app-dmg-macos.sh` + the codesign self-probe; the launchd helper
> (launchctl) + the launch-at-login toggle; `release.yml` (authored, not
> run — no Actions minutes); `tauri-plugin-updater` (pinned pubkey, GitHub
> Releases); the Tart clean-machine harness; the pending-public Homebrew
> Cask. **All ten acceptance criteria met (2026-06-13):** a real Developer
> ID-signed + notarized DMG (Gatekeeper-accepted), the in-app 0.7.0→0.7.1
> update e2e on a Tart VM (signature-verified, daemon updated alongside),
> onboarding ~40 s. Deep-dive: `docs/architecture/app.md`; normative rules in
> `invariants.md` "Control-plane app + distribution"; as-built per-item
> notes below.
> **Note (2026-12-25):** what the 0.7.0→0.7.1 run showed as updated is the
> daemon's file in the app. The harness's `verify` reads that file's version,
> whether the launchd job is loaded and whether the endpoint answers, not the
> version of the daemon that runs. By the code, that one stays the old one until
> it is started again; since #1090 the app offers this as a refresh. So criterion 7
> was met for the file alone; the re-run is `owed/release-readiness/t9/26`.
> **Remaining to a tagged PUBLIC release** (the separate soft-public-
> availability gate, NOT phase-8): CI signing secrets + an Actions-budgeted
> `release.yml` run; the ADR-0009 go-public/licensing items; the
> launchctl→SMAppService revisit. See `docs/release-engineering-followups.md`
> and `docs/prds/v1.0/phase-8.6-close-checklist.md`.
> **Priority:** v1.0's final phase — the flagship UX surface and the distribution channel; close stamps **`0.8.0`** (v1.0 feature-complete; the soft-public-availability gate is a separate checklist, see design-notes decision 6).
> **Executor plan (four sessions):**
> - **Session A = 8.1 (PTY attach)** — Claude **Fable 5, high**, per-turn **max reserved**: new guest-facing surface live-proven on both platforms — the 4.7/7.4 territory class.
> - **Session B = 8.2 + 8.3 (async jobs + app scaffold)** — Claude Opus 4.8, **xhigh**: foundational — the job pattern everything UI-facing rides, and the toolchain/codegen scaffold everything downstream builds on.
> - **Session C = 8.4 + 8.5 (the surfaces)** — Claude Opus 4.8, **high**: frontend CRUD against codegen'd types over existing daemon RPCs; template-class once the scaffold exists.
> - **Session D = 8.6 (onboarding + distribution + close)** — Claude Opus 4.8, **xhigh**: signing/notarization/launchd-helper plumbing is operationally fiddly and **stop-and-ask heavy by design** — real `codesign`/`notarytool` runs against the founder's account happen with the founder in the loop.
> - No Sonnet (nothing trivial enough to justify switches). The CLAUDE.md condensing pass flagged at 7.5 (~6k over ceiling) rides Session A's setup turn or lands as standalone 0.7.x housekeeping — executor's call, not chained into milestone commits.
> **Sequencing:** After phase-7 (`0.7.0`). Requires nothing new from the daemon beyond 8.1/8.2's additions; consumes everything phases 1–7 built. Read [`phase-8-design-notes.md`](phase-8-design-notes.md) first; its six decisions are locked.
> **Estimated effort:** 3–4 weeks.

## Phase summary

This phase ships the operator's control plane — a **Tauri 2.x** app (Svelte 5 runes + TypeScript — React the recorded fallback behind a one-pane tripwire — Rust core reusing the existing client crates wholesale, Rust↔TS types codegen'd so drift is a build error) — plus the two daemon-side capabilities it needs: **PTY attach** (the interactive-terminal substrate, landing once in the agent + control protocol for both platforms) and the **async-job pattern** (`future/0018` cashing in for `recipe_launch` and `calibrate_pool`). Five launch surfaces: onboarding, recipes + launch + the attached terminal, pool/backend status, routing (preset/aliases/the dry-run explain view), credentials. Distribution: signed + notarized DMG with the daemon as a bundled launchd helper, `tauri-plugin-updater`, Homebrew Cask secondary.

The app's relationship to oMLX is governed by **four normative tenets** (design-notes decision 1): never manage the engine; the launch surface is the recipe surface; routing is fleet policy, not a better toggle; integrate as adjacency. oMLX's own app grew a host-level launcher hub — the engine's cockpit; this app is the fleet's — and the division is stated, not hidden.

## Goals

1. **PTY attach** end-to-end: agent `openpty` + `tty` exec mode, stdin/resize/output frames on the control protocol, the IPC mode-switch attach connection, `proxenos-test-client attach`, live-proven both platforms.
2. **Async jobs**: submit/status/list IPC (new tags), the in-daemon job registry (in-memory, session-scoped, restart-non-surviving — recorded), `recipe_launch` + `calibrate_pool` as v1 consumers, synchronous forms kept as wrappers, no new audit kinds, the 0018 resolution note at close.
3. **The app scaffold**: `app/` in the monorepo, the Tauri core crate in the workspace consuming the existing client crates (wire codec/handshake/discovery/errors — never reimplemented), the `ts-rs`/specta codegen pipeline (drift = build error), Bun pinned + committed `bun.lock` + the JS audit check in CI, `svelte-check` in the gate, the shell/navigation/daemon-connection skeleton.
4. **The five surfaces** per design-notes decision 5 — including the dry-run **explain view as the policy live-preview** (no new daemon surface; the explanation machinery was built for this) and the recent-`route.decided` feed riding backend status.
5. **The terminal pane**: xterm.js wired to the PTY frames via a Tauri stream channel — the one-click "Claude Code in a sandbox, attached" experience.
6. **The oMLX tenets implemented**: deep-link affordances (oMLX.app detection), onboarding's register-a-running-oMLX flow and coexistence framing, no engine-management UI anywhere, the calibrate consequence dialog.
7. **Credential surface** including the `sk-ant-oat` refusal surfaced with the subscription-mount-pattern pointer.
8. **Distribution**: DMG signed + notarized in CI (`notarytool`), the daemon as launchd helper in the bundle, `tauri-plugin-updater` with pinned pubkey + static signed manifest, Homebrew Cask, update path verified end-to-end (install vN → update vN+1, daemon helper updated alongside). *(Note, 2026-10-30: verified on the updater of its day; the re-run on the updater and plugins #791 moved is `owed/release-readiness/t9/26`.)* *(Note, 2026-12-25: the daemon's file, not the daemon that runs; see the note in the status block.)* *(Note, 2026-12-28: the update file is signed, the manifest is not; see invariants.md, the updater's trust model.)*
9. **Onboarding under 10 minutes** for a user with oMLX already installed (the sketch's goal, kept as acceptance).
10. The landscape entry (oMLX integrations pane; the 0017 foil; the revisit rule); docs; **`0.8.0`** + the as-built pass.

## Non-goals

- **The full audit browser** — stretch, not launch-blocking; the CLI carries the deep audit story in v1.0, the status-pane feed is the down-payment.
- **A SwiftUI shell** — the recorded deviation, with the replaceable-shell escape hatch (design-notes decision 2). **Mac App Store** — ruled out by the launchd helper, recorded.
- **Linux app packaging** — Tauri makes the build nearly free, but v1.0 ships the Mac DMG; Linux packaging is a fast-follow, not a phase-8 deliverable.
- **Engine management of any kind** (tenet 1) — no downloads, quantization, pin/TTL, engine-bench UI.
- **Policy *authoring*** — the app selects presets and edits aliases (the phase-6 line: never authors scorers).
- **Multi-user, remote daemon connections, telemetry** — v2 territory; the app speaks to the local daemon's UDS as the operator, full stop.
- **Job persistence across daemon restarts** — recorded limitation of the v1 job registry.

## Background

### What it consumes

Every daemon surface the app needs exists: the IPC protocol + client crates (foundation, 4.8), recipes + `recipe_launch` (4), credentials + the broker (foundation, 5), pools/backends/calibrate (1/2/5/6), routing presets/aliases/dry-run-explain (6), the endpoint + structural attribution feeding `route.decided` (7). The two gaps are exactly 8.1 and 8.2 — both were *pre-recorded* (PTY attach in the harness-architecture discussion; async status as `future/0018` with phase-8 named as the expected trigger).

### The oMLX context (decision 1's basis)

oMLX's app now ships an Integrations pane: `omlx launch <harness>` convenience launchers (Claude Code, Codex, OpenCode, OpenClaw, Hermes, Pi, Copilot), a Cloud/Local toggle, per-integration model defaults, shared MCP config — host-level, env-wired, unsandboxed, single-engine. The territorial analysis and the four tenets are design-notes decision 1; the short form: the engine's cockpit grew a launcher hub, this app is the fleet's cockpit, the one overlapping button is divided honestly, and oMLX remains the supplier whose improvements accrue to Proxenos pools. The landscape entry records the trend (orchestrators consolidating at host-level launchers — the 0017 containment foil) and the revisit rule.

## Architecture

### 8.1 — PTY attach (daemon/agent/protocol; no app code)

Per design-notes decision 3. Agent: `openpty`, exec-on-slave with `TERM`, master-fd shuttling beside the existing exec-worker thread model. Protocol: `tty` exec mode + stdin/resize/output frames. IPC: an `attach` request (next free tag) answered once, then **the connection mode-switches into a raw bidirectional PTY pipe** until close — one connection per attach (the lean; the executor grounds mode-switching against the dispatch loop and stop-and-asks if it fights the framing). `proxenos-test-client attach <sandbox>` in raw mode. Live tests on both platforms: an interactive session against a real guest (spawn a shell, type, resize, Ctrl-C, EOF) — the suites' gating pattern.

### 8.2 — Async jobs

Per decision 4. A `JobRegistry` in the kernel (in-memory; job id, kind, state, result/error, timestamps; session-scoped visibility); `submit_*`/`job_status`/`job_list` tags; `recipe_launch` and `calibrate_pool` gain submit forms whose sync originals delegate through the same internals (one implementation, two doors). No new audit kinds. Test-client gains `--async` flags + `job status/list`.

### 8.3 — The scaffold

`app/` (Vite + Svelte 5 runes + TS) and `app/src-tauri` (workspace member) — the Tauri core wires the client crates to typed commands and event channels; `ts-rs`/specta codegen runs in build with a CI check that regenerated types are committed; Bun pinned (`.bun-version`; CI installs exactly that), `bun.lock` committed + the audit story verified and wired (`bun audit`/dependabot-equivalent — the executor verifies current support and notes which); `svelte-check` wired into the gate beside the codegen check; the app shell: navigation, daemon connect/handshake/capability discovery, connection-state surface, and the status skeleton. Tauri hardening defaults: CSP, no remote content, the allowlist minimal. **8.3's first pane is the framework-and-toolchain trial — the design-notes tripwires (Svelte→React, Bun→npm) fire at this milestone's review or not at all.**

### 8.4 — Status + routing surfaces

Backends/pools (reachability, version, residency, class, throughput, last-probed), calibrate with the consequence dialog (async job), the `route.decided` feed, deep-links per tenet 1; routing: daemon-default preset selection, the alias editor, the dry-run explain view (target + flags → ranked chain with factor breakdowns — the live preview).

### 8.5 — Credentials + recipes + the terminal

Credential enroll/rotate/revoke + handle/use visibility (+ the `sk-ant-oat` refusal UX); recipes list/edit/disable, async launch, sandbox status, and the xterm.js pane on the PTY stream — launch-and-attach as one flow.

### 8.6 — Onboarding + distribution + close

Onboarding (detect/register oMLX, hosted configure-or-skip, the seeded recipe, the coexistence framing, the 10-minute goal); a minimal **Settings pane** (founder-recorded at the 8.4 review: connection/state-dir override, refresh-cadence knobs, app/daemon facts — scope settled at 8.6 planning); DMG + codesign + notarytool in CI; the launchd-helper bundling (the known papercut zone — budgeted, founder-in-the-loop for signing operations) **plus the daemon launch-defaults `config.toml` the helper reads instead of hardcoded plist flags** (design-notes decision 6 — `<state_dir>/config.toml`, precedence flag ▸ env ▸ file ▸ default; app UI prefs stay in localStorage); `tauri-plugin-updater` + manifest + key handling; Homebrew Cask; the end-to-end update verification; docs (`app.md` deep-dive or equivalent), landscape entry, README as-built, CLAUDE.md, **`0.8.0`** + the PRD as-built pass + the 0018 resolution note.

## Normative invariants (what reviewers must protect)

- **The four oMLX tenets** (design-notes decision 1) — no engine-management UI; recipe-surface launching only; fleet-policy framing; adjacency integration.
- **The wire protocol has exactly one client implementation** — the Rust crates; the app's TS layer speaks codegen'd types over Tauri commands, never raw frames.
- **Codegen or it didn't happen**: Rust↔TS type drift is a build error, CI-enforced.
- **The PTY pipe carries bytes, not policy** — attach is capability-gated like every sandbox operation; the mode-switched connection adds no new authority.
- **Jobs add no audit kinds and no authority** — the wrapped operations' gates and audit are unchanged; kinds stay **43**.
- **Updater key pinned; no remote content in the WebView; lockfile committed; the JS audit check green in CI (`bun audit` or equivalent per the 8.3 verification).**
- **The daemon helper updates with the app** — one version, one bundle (the sketch's piggyback rule). *(Note, 2026-12-25: the daemon's file, not the daemon that runs; see the note in the status block.)*

## Testing strategy

8.1's live interactive sessions on both platforms (the only honest PTY test); 8.2's job lifecycle units + e2e through the daemon socket; the codegen CI check; component-level frontend tests kept minimal-and-boring (the bespoke surface is small by design — ecosystem components do the heavy lifting); the distribution dry-run (a signed, notarized, installed, *updated* build before close — acceptance, not aspiration); the 10-minute onboarding walked on a clean machine.

## Acceptance criteria

1. PTY attach live-proven both platforms (interactive shell: type/resize/Ctrl-C/EOF); `test-client attach` works; the app terminal rides the same frames.
2. Async submit/status/list for both long RPCs; sync forms unchanged; jobs session-scoped; kinds stay 43; 0018 marked resolved.
3. The scaffold per §8.3 with codegen drift-checking, `svelte-check`, and the JS audit check in CI.
4. The five surfaces functional per design-notes decision 5, including the explain view and the `route.decided` feed.
5. The oMLX tenets visibly implemented (deep-links, onboarding coexistence framing, zero engine-management UI) and the landscape entry landed.
6. The `sk-ant-oat` refusal surfaced with the mount-pattern pointer.
7. A signed, notarized DMG installs on a clean machine; the launchd helper registers; **an in-app update from vN to vN+1 completes with the daemon updated alongside**. *(Note, 2026-12-25: the daemon's file, not the daemon that runs; see the note in the status block.)*
8. Onboarding under 10 minutes with oMLX already installed.
9. Docs/README/CLAUDE.md as-built; **`0.8.0`**; the PRD as-built pass.
10. Standard gate green; the JS toolchain (Bun) scoped to `app/`; no new audit kinds; no daemon behavior changes outside 8.1/8.2.

## Risks and open questions

- **The launchd helper inside a notarized bundle** — the phase's known papercut zone (entitlements, hardened runtime, helper signing); Session D's stop-and-ask posture exists for it; the founder's account is active and in the loop.
- **IPC mode-switch vs the dispatch framing** (8.1) — the lean is the dedicated-connection switch; if the dispatch loop fights it, that's a stop-and-ask, not an improvisation.
- **xterm.js ↔ Tauri stream plumbing** — well-trodden but fiddly (backpressure, resize timing); wiremock-class tests can't cover it, the live session is the truth.
- **WebView quirks** — accepted with the stack decision; the genre (dashboards/tables/forms/terminal) is web UI's home turf.
- **Two-toolchain tax** — bounded by design: Bun scoped to `app/` and version-pinned, `bun.lock` + the audit check, the bespoke-frontend surface minimized via ecosystem components. The Zig→Rust transition exposure is accepted and gated: stable today is the mature Zig codebase; the rewrite-crossing gate (design-notes decision 2) governs the upgrade; stable-channel bugfix limbo during the transition is the residual risk, with the npm fallback mechanical. *(Superseded 2026-10-01: crossed at Bun 1.4.2 and the gate retired — design-notes decision 2's dated note.)*
- **Runes idiom variance** (Svelte-4 habits blended into runes code by the executor) — mitigated by the CLAUDE.md pinned idioms + `svelte-check` in the gate + the one-pane tripwire; if it fires, the swap happens while exactly one pane exists.

## What this phase does NOT cover

The audit browser (stretch); SwiftUI/MAS/Linux packaging (recorded); engine management (tenet 1); policy authoring; multi-user/remote/telemetry; job persistence; the v1.0 soft-public-availability gate itself (its own checklist — the product brief remains an outstanding follow-up).

## Open questions deferred to implementation

- The attach tag number + frame layout (executor grounds against the protocol's free space and the dispatch loop).
- Job-id type (UUID, the house family) and the registry's eviction policy (lean: completed jobs retained for the session, capped ring).
- Whether the `route.decided` feed polls or rides a streamed tail (lean: poll in v1 — boring; a streamed audit tail is the audit-browser's problem later).
- The Tauri event-channel shape for PTY bytes (binary payload vs base64 — executor benchmarks the obvious and picks; note which).
