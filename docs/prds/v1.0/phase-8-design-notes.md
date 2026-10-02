# Phase-8 design notes — control plane app + distribution (locked)

> **Status:** Locked. The contract + decision record for [`phase-8-control-plane.md`](phase-8-control-plane.md). Captures the oMLX relationship tenets, the UI stack (a recorded deviation from the sketch's SwiftUI line), the PTY-attach architecture, the async-job pattern (`future/0018` cashing in), the five launch surfaces, and the distribution mechanics.
> **Date:** 2026-06-12

## Decision 1 — The oMLX relationship: four tenets and a revisit rule

oMLX's own app has grown an **Integrations pane**: host-level, env-wired convenience launchers (`omlx launch claude|codex|opencode|openclaw|hermes|pi|copilot`), a two-state Cloud/Local toggle, per-integration default models, a shared MCP config. What it is *not*: no sandboxing, no network policy, no audit, no credential brokering, no multi-backend. The engine's cockpit grew a launcher hub. The cores don't collide — oMLX is the **engine** (and Proxenos's supplier: every engine improvement accrues to Proxenos pools); Proxenos is the **containment/brokering/fleet plane**. The one real overlap is two "run Claude Code locally" buttons, and the division is stated, not hidden: oMLX's is the quick, trusted, unsandboxed, single-engine launch; Proxenos's is the contained, policy-bounded, audited, any-backend launch.

The tenets (normative; reviewers protect them):

1. **Never manage the engine.** No model downloads, quantization, pin/TTL, or engine-bench UI in the app — deep-link out ("Manage in oMLX," detecting oMLX.app presence) wherever intent is engine-shaped. The one deliberate touch-point stays: `pool calibrate` drives oMLX's *own* bench (complementary by construction, invariant-bounded since 6.4).
2. **The launch surface is the recipe surface.** Sandboxed, policy-bounded, audited — never a host-level launcher farm. Docs name oMLX's launcher as the right tool for the unsandboxed quick path.
3. **Routing is fleet policy, not a better toggle.** Presets/aliases/dry-run-explain govern *brokered* traffic; oMLX's Cloud/Local governs *its* launches. Onboarding states the coexistence.
4. **Integrate as adjacency.** oMLX is a registered backend; the app surfaces its health and pools, links out for engine ops, and onboarding detects a running instance and offers to register it.

**Landscape entry** (`docs/architecture/landscape.md`, beside IronClaw): the Integrations pane as launcher-hub consolidation — OpenClaw/Hermes/Pi launched host-level-trusted is the foil to the `future/0017` containment thesis. **Revisit rule:** if oMLX grows sandboxing or multi-backend brokering, the territorial calculus reopens; until then the differentiation (containment + fleet + audit) holds.

## Decision 2 — Stack: Tauri 2.x, Svelte 5 (runes) + TypeScript, Bun (pinned)

A **recorded deviation** from the sketch's "Native macOS app (SwiftUI)" line, decided with the founder (who is deliberately hands-off on frontend):

- **Tauri 2.x**, the existing Rust client crates reused wholesale in the Tauri core — the wire codec, capability handshake, discovery, and error mapping are **never reimplemented in a second language** (the cross-language drift surface that motivated SwiftUI's rejection).
- **Svelte 5 (runes) + TypeScript + Vite** — signals are the better-fitting model for an app that is mostly live-updating dashboards plus a streaming terminal: state propagates to exactly the cells that read it, no dependency arrays or stale closures exist to get wrong, and a large share of mistakes surface at *compile time* via `svelte-check` rather than as subtle runtime misbehavior (the worst failure class for a delegated codebase). "Modern" per the founder's criterion: signals are where the industry converged. The executor-reliability risk (Svelte-4 idioms blended into runes code) gets the house treatment — **pinned idiom rules in CLAUDE.md** ("Svelte 5 runes only — no stores, no `$:`, no legacy reactivity") **plus `svelte-check` in the acceptance gate**, the discriminant-tripwire pattern applied to a framework. Blessed components: **TanStack Table/Virtual** (framework-agnostic cores, first-class Svelte adapters), **shadcn-svelte/bits-ui** (dialogs/forms). **React is the recorded fallback behind a one-pane tripwire**: 8.3's first pane is the framework trial — idiom drift despite the rules, or a needed component with no good Svelte path, at that review ⇒ swap to React *then*, while exactly one pane exists; the Tauri/IPC/codegen layers are framework-agnostic, so the blast radius is the pane code only.
- **Rust↔TS types are codegen'd** (`ts-rs` or specta) from the Rust structs — drift is a build error, the discriminant-lockstep discipline extended across the language boundary.
- **Bun from day 1 (pinned), with the rewrite-crossing gate.** The founder's call, and the analysis supports it once a framing error is corrected: *adopting Bun is not adopting the Rust rewrite* — the stable channel ships the mature Zig implementation while the Zig→Rust transition (merged upstream 2026-05; v1.3.14 the last Zig release) proceeds, so a pinned stable Bun today is the battle-tested codebase and the version pin controls when we cross the boundary. Greenfield is also the cheapest adoption moment — the npm-then-migrate path was a planned migration to the same destination, given the alignment argument (Anthropic owns Bun; Claude Code ships as a Bun executable; it is plausibly the long-term boring choice in this project's own toolchain ecosystem). **Role stays narrow and stated:** package manager + script runner only — Vite remains the bundler (Tauri's assumed path; Bun's bundler is not adopted without its own decision), and no shipped artifact executes under Bun (static assets in the WebView; the backend is Rust). Guardrails: the version pinned (`.bun-version`; CI installs exactly that), `bun.lock` committed, **the rewrite-crossing gate** (never canary; upgrade into the Rust core only once it is the *stable* channel with a few patch releases of soak — the previously recorded flip condition, repurposed as the upgrade gate), the audit story verified and wired at 8.3 (`bun audit`/dependabot-equivalent for `bun.lock` — the executor verifies current support and notes which), and **npm as the recorded fallback behind the same one-pane tripwire as React**: if Bun breaks the dev loop at 8.3's review, swap then — `package.json` is toolchain-portable; the blast radius is the lockfile and a CI line.

  > **Superseded (2026-10-01): the rewrite-crossing gate is retired.** Its
  > condition was met — the Rust core has been the stable channel since 1.4.0
  > (2026-08-20), and 1.4.2 has been `latest` since 2026-09-05 — and the
  > operator then removed the gate from `invariants.md`. Bun moved 1.3.14 →
  > 1.4.2 in `.bun-version` and in the four guest images' digest-pinned donor
  > stage. The rest of the decision stands: the role (package manager +
  > script runner only), the pin, the committed `bun.lock`, the audit lane,
  > and npm as the fallback. The decision text above is kept as the record.
- **xterm.js** for the terminal pane — the most battle-tested embeddable terminal (VS Code's), and the surface the phase hangs on.
- **The UI shell is replaceable by construction**: everything rides the daemon IPC boundary, so a SwiftUI shell later (if a consumer-flagship pivot makes native feel the product) is additive work, not a rewrite. Recorded as the deviation's escape hatch.

## Decision 3 — PTY attach (milestone 8.1; the standing plan, now due)

The interactive-terminal substrate, landing **once** in the agent + control protocol (uniform across youki UDS and AVF vsock — the phase-4 architecture's payoff):

- **Agent side:** `openpty`; the exec target runs on the slave with `TERM` set; the agent shuttles master-fd bytes.
- **Protocol:** the control protocol gains a `tty: true` exec mode, stdin frames (client→guest), a resize frame (→ `TIOCSWINSZ`), and PTY output frames. **The IPC side mode-switches**: an `attach` request (new tag) is answered once, then **that connection becomes a raw bidirectional PTY pipe** until close — one connection per attach, no multiplexing (the lean; the executor grounds it against the dispatch loop's actual shape and stop-and-asks if mode-switching fights the framing).
- **Clients:** `proxenos-test-client attach <sandbox>` (raw-mode terminal) rides along; the app's xterm.js pane consumes the same frames via a Tauri event/stream channel.
- Ctrl-C is just byte `0x03` in raw mode — the guest PTY raises the signal; no signal plumbing.
- Live-proven on **both platforms** (the 4.7/7.4 discipline; this is new guest-facing surface).

## Decision 4 — Async jobs: `future/0018` cashes in (milestone 8.2)

The recorded shape, built once, generic: **submit → job id → status poll**, with the existing synchronous RPC forms kept as thin wrappers (CLI ergonomics unchanged). v1 consumers: `recipe_launch` and `calibrate_pool` — the two recorded long RPCs. A small in-daemon job registry (in-memory; jobs are operator-session-scoped and do not survive daemon restart — recorded, not hidden); new IPC tags for submit/status/list; **no new audit kinds** (the underlying operations already audit — `recipe.launched`, the calibrate path; a job wrapper double-auditing would be noise). The app's launch and calibrate buttons are the first UI consumers; 0018's doc gains its resolution note at close.

## Decision 5 — The five launch surfaces (and the explain view doing double duty)

Launch-blocking (the sketch's seven, cut to five with the founder):

1. **Onboarding** — detect a running oMLX, offer to register it; configure-or-skip hosted; the seeded `claude-code` ready; the under-10-minutes goal is an acceptance item. States the oMLX coexistence (tenet 3).
2. **Recipes + launch + sandbox** — enrolled recipes, edit/disable, async launch (decision 4), per-recipe sandbox status, and **the terminal** (decision 3) — the one-click "Claude Code in a sandbox, attached" experience the sketch promised.
3. **Pool/backend status** — backends with reachability/version, pools with residency/class/throughput/last-probed; the calibrate button (async, with the fault-in consequence dialog); deep-links out per tenet 1. A recent-`route.decided` feed rides this pane cheaply (the audit-browser down-payment).
4. **Routing** — preset selection (the daemon default), the alias editor (the drift-tolerant layer, CRUD over the existing tags), and the **dry-run explain view — which *is* the sketch's "visual policy editor live preview"**: target + flags in, the ranked chain with per-candidate factor breakdowns out. The explanation machinery was built for this; no new daemon surface.
5. **Credentials** — enroll (with the `sk-ant-oat` refusal surfaced kindly, pointing at the subscription mount pattern), rotate, revoke, per-credential handle/use visibility from the existing audit kinds.

**Stretch, not launch-blocking:** the full audit browser (chronological, filterable). The deep audit story ships in v1.0 via the CLI; the app's feed is the visible down-payment.

## Decision 6 — Repo placement and distribution

- **Monorepo**: `app/` at the workspace root — the Tauri core crate joins the workspace (the codegen and client-crate coupling is tight; strategos earned a separate repo on trust-boundary and compile-target grounds that don't apply to the operator's own control plane); the JS toolchain (Bun) is scoped to `app/` and never touches the crates.
- **Distribution:** signed + notarized **DMG** primary (the founder's Apple Developer account is active); **Homebrew Cask** secondary; **`tauri-plugin-updater`** in place of the sketch's Sparkle — the same zero-infra model (signed static manifest on a CDN, pinned public key in the app). **The daemon ships inside the bundle as a launchd helper** (login-item registration via the Tauri side; the helper-in-notarized-bundle path is a known papercut zone — budgeted as such). **No Mac App Store** (the launchd helper ruled it out regardless of UI stack — recorded).
- **Daemon launch-defaults config file (TABLED for the distribution build; raised at the 8.5/8.6 Settings-pane review, decided to defer here).** The bundled launchd helper needs its non-default launch settings (above all `--http-listen`, which must be **on** so the app/CLI reach the loopback endpoint) without hardcoding flags into the signed plist's `ProgramArguments` — editing those would mean an app update or hand-editing a system file. The decision, to **implement in the distribution milestone, not before**:
  - **A daemon-read config file at `<state_dir>/config.toml`** (beside `node-name`/`socket-path`/`state.db`), *not* a `~/.proxenos/` home dotfile — keeping daemon config with daemon state respects the `--state-dir` override and avoids fragmenting the two. The launchd plist then just runs `proxd`; launch defaults live in the editable file.
  - **Precedence `flag > env > config file > built-in default`** — so the dev loop (today's flags + `PROXENOS_*` env, e.g. `--http-listen 127.0.0.1:8645 PROXENOS_POOL_PROBE_INTERVAL=10`) keeps working byte-for-byte unchanged; the file only supplies what neither flag nor env set.
  - **Contents = the existing env-backed launch defaults only** (`http_listen`, `pool_probe_interval`, `route_policy`, `log_level`, `backend`; see `crates/proxenos-daemon/src/cli.rs`). **App UI preferences stay client-side in the app's localStorage** (`settings.svelte.ts` — refresh cadence, the state-dir override): the daemon never reads them, and the state-dir override specifically *can't* live in a state-dir file (the app needs the state dir to find it — chicken-and-egg). The two config domains stay separate.
  - **Cost when built:** a one-place layering change in `cli.rs`/startup + a config dep (`toml` for a human-friendly file — already transitive, would be promoted to a direct workspace dep — or `serde_json`, already a direct dep, if JSON is acceptable). **This is new daemon behaviour, so it brushes acceptance #10 ("no daemon behaviour changes outside 8.1/8.2") and is a deliberate distribution-milestone decision, planned up front in that thread — not a casual add.**
- **v1.0 gate note:** phase-8 close (`0.8.0`) is *feature-complete*, not v1.0 ship — the README's soft-public-availability gate (product-brief metrics, quality bar, update-mechanism verification) has its own checklist, and the product brief itself is a still-outstanding follow-up.
