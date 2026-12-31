# PRD: phase-10 — Linux app + AppImage packaging

> **Status:** Draft, ready for the executor to turn into an implementation plan.
> **Priority:** The Linux bring-up of the control-plane app (which has only ever built on macOS), packaged as a **self-contained AppImage** (the sole Linux vehicle — Flatpak dropped, see design notes), and the discharge of phase-9's deferred hard gate, the **Linux youki→LM Studio brokered flagship**. Together this is the "UI + backends e2e on Linux" goal LM Studio was added to enable. Close bumps the workspace minor to **`0.10.0`**.
> **Read first:** [`phase-10-design-notes.md`](phase-10-design-notes.md) — its seven decisions are locked, above all: AppImage is the only vehicle (a Flatpak's bubblewrap cannot host `proxd`'s rootless youki containers); `proxd` is **bundled-for-convenience-now with a clean split-out seam** for later standalone distribution (decision 3); the build uses a **systemd user service** so it works on immutable distros without touching the base.
> **Model/effort plan (three sessions; Opus 4.8 only — Fable 5 is not currently available, so xhigh effort is the risk lever and genuine unknown-unknowns escalate via stop-and-ask, not a model bump):**
> - **Session A = M1** — **Opus 4.8, xhigh**: the inherited Linux brokered flagship is live-guest territory (the phase-9 debt). It may be quick (the daemon-side pieces all exist) or surface a Linux-specific integration bug.
> - **Session B = M2 + M3** — **Opus 4.8, xhigh** on M2 (the first-ever Linux Tauri build + the cfg-gate flip across the whole app is fiddly and full of unknowns), **high** on M3 (the `systemd.rs` launchd-port).
> - **Session C = M4** — **Opus 4.8, xhigh** for the app-runs-e2e-on-Linux part, **high** for the AppImage/updater/docs mechanics.
> **Estimated effort:** ~1.5–2.5 weeks (Flatpak's removal trims the longest-tail item).

## Phase summary

Bring the Tauri app to Linux and ship it as a self-contained AppImage. The app's functional code is already platform-neutral and `#[cfg(target_os = "macos")]`-gated with a "Linux fast-follow flips the cfg gates" note; the work is to flip those gates, split the macOS `launchd` daemon-lifecycle from a new Linux `systemd` user-service one, add the webkit2gtk-4.1 build, and produce an AppImage that bundles `proxd`, manages it as a user service, and self-updates via the existing signed endpoint. `proxd` is bundled now but resolved **installed-then-bundled** so a future standalone `proxd` distribution is a smooth follow-up (decision 3). The phase also discharges phase-9's hard gate (the Linux youki→LM Studio brokered flagship, daemon-side, front-loaded on the devbox) and proves the app *observing* it on Linux (LM Studio detected, pools rendered, the `route.decided` feed live, the terminal pane attached to the Claude Code sandbox) — the full e2e. No daemon/transport/routing/credential/audit change; kinds stay **43**.

## Goals

1. **The inherited gate:** the Linux youki→LM Studio brokered flagship passes (gated e2e, devbox + headless LM Studio), **recorded** — Claude Code in a sandbox → daemon → LM Studio, `route.decided` attribution asserted, alias default unedited. (Phase-9's deferred acceptance, discharged.)
2. **The Tauri Linux build:** the cfg-gates flipped (functional modules cross-platform; `launchd` macOS-only; new `systemd` module); webkit2gtk-4.1 build green; Linux bundle `targets` add `appimage` (+`deb` convenience); a **CI Linux Tauri build job** producing the AppImage; macOS not regressed.
3. **The Linux daemon lifecycle (`systemd.rs`):** install/start/stop/status a `proxd` systemd **user** service (the `launchd.rs` mirror), `proxd` resolved **installed-then-bundled** (decision 2/3), the app managing it; the version-check-and-refresh-on-connect behavior, respecting an externally-managed `proxd` (decision 4).
4. **AppImage (the sole vehicle):** self-contained (GUI + bundled `proxd` + webkit2gtk-4.1), `tauri-plugin-updater` retained (the GitHub `latest.json` endpoint + minisign pubkey, `{{target}}=linux` artifacts); runs end-to-end on Linux incl. immutable distros (user-service, no base-image change).
5. **The app runs e2e on Linux (the capstone):** connected to the daemon, onboarding detects LM Studio and the oMLX card degrades cleanly (oMLX absent on Linux), pools render with residency, the `route.decided` feed shows the brokered request, and the **terminal pane** (xterm over PTY attach, devbox-gated) attaches to the Claude Code sandbox.
   > **Note (2026-12-29):** since #1193, Setup has no card for oMLX on any system. It has one row for each model server that it finds (rr-operator-3279, rr-operator-3284).
6. **The `proxd` split-out seam recorded** (`future/0028`): the resolution precedence in place, the standalone-distribution direction and its mesh connection documented — not built.
7. Docs (`docs/architecture/linux-packaging.md`: the AppImage vehicle, the systemd-user-service lifecycle, the installed-then-bundled `proxd` resolution, the updater + Linux daemon-refresh, the Flatpak non-goal rationale, the immutable-distro story); landscape/README as-built; **`0.10.0`**.

## Non-goals

- **Flatpak / running `proxd` in any sandbox** — structurally infeasible (nested rootless userns under bubblewrap); recorded non-goal with rationale.
- **Snap, AUR, deb-as-distribution, Windows** — `deb` is a build convenience only.
- **Splitting `proxd` into a separate distribution *now*** — the *seam* is built (decision 3) and the direction recorded (`future/0028`); the split itself is a follow-up.
- **The `future/0052` rootless-hosted-CI PTY substrate fix** — the terminal pane is **devbox-proven**, gated like the other live tests.
- **Any daemon/transport/routing/credential/endpoint/audit-kind change** — client-and-packaging phase; kinds stay **43**; no new app features beyond what Linux requires.
- **The `future/0027` calibrator, mesh** — both remain deferred (mesh is the next phase; decision 3's seam is its on-ramp).

## Background

LM Studio (phase-9) gave Linux a local backend Claude Code can reach, explicitly to enable this phase. The app, however, has only ever built on macOS — CI compiles only the cross-platform ts-rs half on ubuntu, and every functional module is `macos`-gated (with the "fast-follow flips the gates" note). The daemon side is already cross-platform and Linux-exercised (the youki sandbox, the LM Studio adapter, the rootless-userns CI workaround), so the inherited brokered flagship is a daemon-side gate that can be discharged early and independently. The novel surface is (a) the first Linux Tauri build, (b) the Linux daemon-lifecycle, and (c) AppImage packaging — and the **immutable-distro fit** (the user's target) is what makes the AppImage + systemd-user-service shape the right one: nothing touches the base, no Flatpak sandbox to fight.

## Architecture

The functional bring-up is a **cfg-gate flip**, not a rewrite: `daemon`/`pools`/`routing`/`attach`/`onboarding`/`credentials`/`endpoint`/`jobs`/`audit`/`recipes`/`settings` widen from `#[cfg(target_os = "macos")]` to `any(macos, linux)`; `launchd` stays macOS-only; a new `systemd` module is the Linux daemon-lifecycle (`systemctl --user` over a `~/.config/systemd/user/proxd.service`, the `proxd` path resolved installed-then-bundled). Socket discovery (the state-dir `socket-path` file) is already platform-neutral. The AppImage bundles `proxd` + webkit2gtk-4.1 and is self-contained; `tauri-plugin-updater` is retained with Linux artifacts; the daemon-updates-with-the-app invariant becomes a version-check-and-refresh on Linux (decision 4), respecting an externally-managed `proxd`. The brokered flagship and the app's observation of it reuse the phase-7/8/9 machinery unchanged.

## Implementation plan (milestones — the executor refines into a step plan)

### Milestone 10.1 — The inherited brokered flagship (Session A; discharge the phase-9 debt first)
Headless LM Studio on the x86_64 devbox; the env-gated Linux youki→LM Studio brokered flagship test (the `recipes_live_e2e.rs` Linux counterpart to the phase-9 macOS test): `recipe_launch` the seeded `claude-code` → in-guest `claude -p` → daemon → LM Studio `/v1/messages` → assert `route.decided` with `sandbox:<id>` attribution selecting the LM Studio pool, alias default unedited, keyless. **Record the run** (timestamp + transcript, the phase-7/8 discipline). Front-loaded because it is daemon-side and de-risks everything downstream; stop-and-ask if a Linux-specific integration bug appears.

### Milestone 10.2 — The Tauri Linux build (Session B; the foundation)
Flip the cfg gates (functional modules → `any(macos, linux)`; `launchd` stays gated); add the webkit2gtk-4.1 build deps and chase the first-build errors (macОS assumptions hiding in "platform-neutral" code); add Linux bundle `targets` (`appimage`, `deb`); get `cargo tauri build` green on Linux producing an AppImage. Add the **CI Linux Tauri build job** (webkit2gtk-4.1, the bundler, the AppImage artifact, the structural app checks) on the Ubuntu-22.04 glibc floor. Confirm the macOS build still passes. The app launches on Linux (window, panes, connection-state surface) even before the daemon-lifecycle lands.

### Milestone 10.3 — The Linux daemon lifecycle (Session B)
`systemd.rs`: the `launchd.rs` mirror (`systemctl --user` install/enable/start/stop/status over `~/.config/systemd/user/proxd.service`), the `proxd` path resolved **installed-then-bundled** (decision 2/3); wire it into the app's daemon-lifecycle commands behind the Linux cfg; the version-check-and-refresh-on-connect behavior (decision 4), no-op'ing for an externally-managed `proxd`. The app installs, starts, connects to, and observes the daemon on Linux (and on an immutable distro — verify the user-service path needs no root/base change).

### Milestone 10.4 — AppImage + the app e2e on Linux + close (Session C; the capstone)
The self-contained AppImage (GUI + bundled `proxd` + webkit2gtk-4.1), `tauri-plugin-updater` retained with the Linux artifacts + the existing endpoint/pubkey; the release workflow produces and (dark-launch) updates it. Then **the app running e2e on Linux**: from the AppImage, the app installs/starts the daemon, onboarding detects LM Studio (oMLX card degrades cleanly), pools render with residency, the `route.decided` feed shows the brokered request live, and the terminal pane (devbox-gated PTY attach) attaches to the Claude Code sandbox. Manual verify on the devbox (ideally an immutable distro), **recorded**. Then the close: `future/0028` (the `proxd` split seam) + its index row; `docs/architecture/linux-packaging.md`; landscape/README as-built; **`0.10.0`**.

## Normative invariants (what reviewers must protect)

- **`proxd` never runs inside a sandbox-packaged app** — AppImage is unsandboxed by design; Flatpak is a non-goal because the rootless-container daemon can't live in bubblewrap.
- **The cfg-flip adds no authority and does not regress macOS** — the app remains an IPC client; `macos`→`any(macos, linux)` exposes the same client surface, no new commands, no daemon change, macOS still green. Kinds stay **43**.
- **`proxd` resolution is installed-then-bundled** — bundling is a convenience; an externally-provided/managed `proxd` works identically and is not force-refreshed (the split-out seam).
- **The updater path stays signed and single** — AppImage self-updates via the minisign-verified endpoint; no unsigned path introduced.
- **The brokered flagship is real, recorded, and on the devbox** — not authored-and-gated-but-unrun (the phase-9 lesson); the in-phase Linux gate is met with a recorded run.
- **The terminal pane's PTY path is devbox-proven** — gated like the other live tests; no claim that hosted-CI PTY works (`future/0052`).
- (Honesty) the daemon-updates-with-the-app invariant is **macOS-specific**; the Linux realization is a version-check-and-refresh, recorded as such. *(Note, 2026-12-25: not so on macOS either; see the note at decision 4 in the design notes.)*

## Testing strategy

The inherited flagship is the integration truth (devbox, env-gated, recorded). The Linux Tauri build job in CI is the build gate (webkit2gtk-4.1, the AppImage artifact, the structural checks). The app's e2e on Linux is devbox-manual (onboarding detection, pane render, the live `route.decided` feed, the terminal pane attach), recorded — ideally on an immutable distro to prove the user-service path. The macOS path stays green throughout (the cfg-flip must not regress macOS — run the macOS app build + the existing macOS live tests).

## Acceptance criteria

1. **The Linux youki→LM Studio brokered flagship passes on the devbox, recorded** (the phase-9 hard gate, discharged).
2. `cargo tauri build` is green on Linux; the cfg-gates flipped; the CI Linux Tauri build job produces an AppImage; macOS not regressed.
3. `systemd.rs` installs/starts/stops/reports a `proxd` user service with installed-then-bundled resolution; the app manages and connects to it on Linux (incl. an immutable distro); the version-refresh behavior works and no-ops for external `proxd`. *(Note, 2026-12-25: the recorded runs below show the login switch, not a refresh. By the code, the app started from the AppImage took its own `proxd` on `PATH` for an installed one, so the unit named the AppImage's mount and every refresh was refused. #1090 fixes that. One run on one Linux desktop, on 2026-12-26, showed the update, the refresh and a new login: `owed/release-readiness/t9/177`.)*
4. The **AppImage** is self-contained (GUI + `proxd` + webkit2gtk-4.1), runs end-to-end on Linux, and retains the signed `tauri-plugin-updater` path with Linux artifacts.
5. **The app e2e on Linux:** LM Studio detected, pools rendered, the `route.decided` feed live, the terminal pane attached to the Claude Code sandbox (devbox-gated) — recorded.
6. `future/0028` (the `proxd` split seam) recorded with its index row; `docs/architecture/linux-packaging.md` + the as-built pass; **`0.10.0`**; kinds at **43**; no new daemon dep.

## As-built (recorded runs)

- **M10.1 — Linux youki→LM Studio brokered flagship (acceptance #1): MET.**
  Recorded **2026-06-21** on the x86_64 Fedora-Atomic devbox against headless LM
  Studio (`qwen/qwen3.6-35b-a3b`, keyless, default `http://127.0.0.1:1234/v1`).
  The env-gated `live_recipe_launch_claude_code_broker_lmstudio`
  (`crates/proxenos-daemon/tests/integration/recipes_live_e2e.rs`) drove the daemon-seeded
  `claude-code` recipe **UNEDITED** in a rootless youki sandbox → `npm install -g
  @anthropic-ai/claude-code` through the CONNECT egress → `claude -p` brokered to
  local LM Studio, which replied `proxenos`. Structural attribution asserted:
  `route.decided sandbox:fad471fc-… → alias proxenos/default → pool f1525b2b-…`
  (the seeded `proxenos/default` → `AliasTarget::Any` default unedited). The
  phase-9 hard gate (the first local engine to serve Claude Code on Linux),
  discharged. `test result: ok. 1 passed`, 43.04s.

- **M10.4 — AppImage EGL fix + the build (toward acceptance #5).** The
  `tauri build` AppImage did not render on a modern host: the bundled (Ubuntu
  22.04) `libwayland-*`/`libepoxy` collided with the host Mesa 26.1 and the webkit
  web process aborted `Could not create default EGL display: EGL_BAD_PARAMETER`
  (blank/non-native webview — backend-independent, NOT a UI to change). Root cause
  confirmed by excluding those libs so the host's modern copies load (host EGL
  verified healthy: `eglinfo` GBM/Wayland/X11 on radeonsi, Mesa 26.1.3; display
  scale 1, so no XWayland blur). `build-app-appimage-linux.sh` now repacks the
  AppImage as a hard post-build step (extract → exclude `libwayland-*`/`libepoxy` →
  repack with the tauri-downloaded `appimagetool` → assert type-2).
  (Since PR #986 the build uses its own sha256-checked tooling: owed/release-readiness/t13/121.)
  Verified on the
  x86_64 Fedora-Atomic devbox: the repacked AppImage launches and renders the
  **unchanged phase-8 webview** in a native KDE window (server-side decorations,
  the Proxenos bundle icon) — operator-confirmed. Artifact: 188 MB, `proxd` 123 MB
  (real base image embedded), `--appimage-version` → `type2-runtime` (no
  `libfuse2`; the FUSE2-less Atomic hosts run it). The dev Critic pane is enabled
  (`VITE_PROXENOS_CRITIC=1`, temporary dogfooding).

- **M10.4 — app e2e on Linux (acceptance #5): MET.** Operator-run on the x86_64
  Fedora-Atomic devbox **2026-06-21** from the repacked AppImage: daemon started
  via the **Settings → "Start daemon at login"** toggle (M10.3 systemd user
  service — `proxd.service` active, the embedded base image unpacked to
  `~/.local/share/proxenos/base-image/`, recipes + route-aliases seeded);
  **LM Studio onboarded** (`backend.registered` + 4 `pool.discovered`:
  `gpt-oss-120b/20b`, `qwen3.6-27b/35b-a3b`); pools render; the **`route.decided`
  feed live** (10 decisions brokered to LM Studio `qwen3.6-27b`, preset
  `prefer_local`, via the host-loopback endpoint — incl. the dogfood Critic pane);
  and the **terminal pane PTY-attached to a live Claude Code sandbox** (Claude
  Code v2.1.185 launched in a rootless youki sandbox via tag-91 attach — the
  devbox-gated PTY piece, demonstrated in the app), with the **egress policy
  correctly denying** the unauthorized `api.anthropic.com`.
  - **Gap found (pre-existing, out of phase-10 scope):** a terminal-pane-launched
    interactive `claude` does not inherit the inference-wired broker env
    (`BROKER_BASE_URL`/`ANTHROPIC_BASE_URL` is injected into the sandbox's
    main-process OCI spec — `oci_spec.rs`, gated on `inference_wired` — but not the
    PTY exec), so it falls back to `api.anthropic.com` instead of the broker. The
    brokered `claude -p` path itself is the M10.1 recorded flagship (via `exec_in`);
    phase-10 changed nothing on this path (audit kinds 43, no daemon change). Filed
    as `future/0030`, fix targeted **`0.10.5`**.

## Risks and open questions

- **The first Linux Tauri build** — the top-uncertainty item now that Flatpak is gone: webkit2gtk-4.1 availability/version on the build base, the cfg-flip surfacing macОS assumptions in "platform-neutral" code, the glibc floor for AppImage portability across distros (incl. immutable). M2 is xhigh for exactly this.
- **The daemon-refresh-on-Linux** — the version-check-and-redeploy of the user-service `proxd` from the AppImage bundle is more involved than macOS's atomic swap; confirm the refresh path, that a running daemon with live sessions is handled gracefully, and that an externally-managed `proxd` is correctly left alone.
- **Immutable-distro specifics** — confirm the AppImage + systemd-user-service path needs no root/base change on the actual target (Bazzite/ucore), and that rootless youki from the bundled `proxd` works there (it does for the daemon CI; verify from the AppImage).
- **The terminal pane on Linux** — depends on the devbox PTY substrate (`future/0052`); hosted CI cannot exercise it, so the proof is devbox-only.
- **oMLX-card-on-Linux** — onboarding shows an oMLX card that will never detect on Linux; confirm it degrades to a clean "not available on this platform" rather than an error.

## What this phase does NOT cover

Flatpak/any sandboxed packaging (infeasible for the daemon); Snap/AUR/deb-primary/Windows; splitting `proxd` out *now* (seam only, `future/0028`); the `future/0052` hosted-CI PTY fix; the `future/0027` calibrator; any daemon/transport/routing/credential/endpoint/audit change; mesh (the next phase).
