# Phase-10 design notes — Linux app + AppImage (locked)

> **Status:** Locked. The contract + decision record for [`phase-10-linux-app.md`](phase-10-linux-app.md). Brings the Tauri control-plane app to Linux (it has only ever built on macOS), packages it as a **self-contained AppImage** (the sole Linux vehicle), and discharges phase-9's deferred hard gate — the **Linux youki→LM Studio brokered flagship**. Grounded against the as-built tree and current Tauri-2 Linux guidance (verified 2026-06).
> **Date:** 2026-06-20
> **Version:** phase-10 → **`0.10.0`** (phase-as-minor; confirm at close).

## The packaging question, answered first

You asked whether the packaging choice changes anything. It does, decisively in favor of **AppImage as the sole vehicle** — and Flatpak is dropped, for a structural reason: **Proxenos is a control plane for a daemon that creates rootless sandboxes, and Flatpak is itself a sandbox that cannot host one.** `proxd` creates youki containers (unprivileged user namespaces); a Flatpak runs under bubblewrap, where nested rootless userns is restricted — worse on the immutable/AppArmor configs in play. So `proxd`-with-youki cannot run inside a Flatpak, which would relegate Flatpak to GUI-only-plus-a-separately-installed-host-daemon: a two-step install whose sandbox buys little real isolation (the app reaches a host daemon that creates host sandboxes). Not worth the complexity.

**AppImage is the honest, and now only, fit:**
- **Unsandboxed and self-contained** — bundles `proxd` and the webkit2gtk-4.1 runtime, so the app installs/manages the daemon on the host and youki works normally. One download, runs.
- **Immutable-distro native** — the user's target (Bazzite / ublue-ucore and similar): a self-contained AppImage needs no system package install, and the daemon lifecycle uses a **systemd *user* service** (`~/.config/systemd/user/`, writable) rather than a system service or an `rpm-ostree` layer. Nothing touches the immutable base; rootless youki already works on these kernels (the daemon CI's rootless-userns path).
- **Updater-friendly** — `tauri-plugin-updater` supports AppImage self-update, so the phase-8 signed-endpoint updater design carries over unchanged (no Flatpak read-only-`/app` fork to reason about).

Flatpak is recorded as a **non-goal** (design-notes §scope): considered, dropped because the rootless-container daemon can't live in its sandbox.

## Decision 1 — The bring-up shape: flip the cfg gates, split launchd from systemd

The app already anticipated this — *every* functional module (`daemon`, `pools`, `routing`, `attach`, `onboarding`, …) is `#[cfg(target_os = "macos")]` with the comment "Linux fast-follow flips the cfg gates." The functional code is platform-neutral (the daemon connection is socket-discovery over the state-dir `socket-path` file; the panes are backend-generic). So the bring-up is: **widen the gates** from `macos` to `any(macos, linux)` (or unconditional) across the functional modules; keep **`launchd`** macOS-only; add a **`systemd`** module as the Linux daemon-lifecycle counterpart; add the webkit2gtk-4.1 build; get `cargo tauri build` green on Linux. No functional rewrite — a gate flip plus the platform-specific lifecycle split. The macOS path must not regress (the flip is `macos`→`any(macos, linux)`, never a move off macОS).

## Decision 2 — Linux daemon lifecycle: a systemd *user* service (the launchd.rs mirror), forward-friendly to a split `proxd`

`launchd.rs` installs a LaunchAgent plist running a bundled `proxd` via `launchctl bootstrap/bootout`. The Linux counterpart (`systemd.rs`) mirrors it: write `~/.config/systemd/user/proxd.service`, `systemctl --user enable --now proxd` / `disable --now` / `is-active` for install/start/stop/status — the same "the app owns the daemon's lifecycle" surface, chosen as a **user** service precisely so it works on immutable distros without root or base-image changes.

**The `proxd` path is resolved installed-then-bundled** (decision 3's forward seam): the service points at an externally-installed `proxd` if one is found on `PATH`/a known location, else the AppImage-bundled copy. This single precedence rule is what makes the *future* separate distribution of `proxd` a smooth follow-up rather than a rearchitecture — the app is already only a *client* of `proxd` (socket discovery, no in-process link), so bundling is a convenience, not a dependency.

## Decision 3 — `proxd` is bundled-for-convenience now, with a clean split-out seam for later

You flagged wanting to distribute `proxd` separately and split it out later (the natural precursor to headless/mesh nodes). The near-term answer is **bundle `proxd` in the AppImage** (single-download UX), but the design keeps the split clean by construction:
- **Resolution precedence** (decision 2): installed `proxd` wins over the bundled one; a separately-distributed `proxd` later is picked up with no app change.
- **The app never depends on bundling** — it is a pure IPC client; an externally-provided `proxd` (any install method) works identically.
- **Lifecycle is not exclusively app-owned** — if `proxd` is managed externally (its own unit/service), the app's install step no-ops and it just connects.
- **Future-doc** `docs/future/0028-standalone-proxd-distribution.md`: the split direction (a standalone `proxd` release artifact / container image for headless and mesh nodes), the precedence rule already in place, and the mesh connection (headless `proxd` instances are the mesh-era shape). Recorded, not built here.

## Decision 4 — The updater (simplified: one vehicle, one path) and the Linux daemon-refresh

AppImage being the only vehicle collapses the updater story: **`tauri-plugin-updater` is retained as-is** (the GitHub-releases `latest.json` endpoint + the minisign pubkey from phase-8, with `{{target}}=linux`/`{{arch}}` artifacts added; Tauri swaps the AppImage from its `.tar.gz` artifact). No Flatpak disable-fork.

**The "daemon-updates-with-the-app" invariant remains macOS-specific.** On macOS the daemon lived in the bundle and updated atomically; on Linux the GUI updates via the AppImage (which carries a fresh bundled `proxd`), but the *running* service `proxd` is a separate copy. The Linux realization: on connect, the app compares the running `proxd` version to the resolved one and **offers to refresh** the service when they diverge (version-check + redeploy), gracefully handling a daemon with live sessions — *and* respects decision 3 (an externally-managed `proxd` is not force-refreshed). Recorded as the Linux realization of the invariant, not an atomic swap. *(Note, 2026-12-25: on macOS too, an update replaces `proxd`'s file and leaves the running daemon as it is. Since #1090 the app offers the refresh on both platforms.)*

## Decision 5 — The build floor and CI

webkit2gtk-4.1 (`libwebkit2gtk-4.1-dev` to build, bundled into the AppImage to run); build on the **oldest supported glibc** (Ubuntu 22.04, the Tauri-2 floor) for portability across distros (incl. immutable ones with same-or-newer glibc). The CI gains a **Linux Tauri build job** (today only the cross-platform ts-rs half compiles on ubuntu — the Tauri half has only ever built on macOS); it produces the AppImage artifact and runs the structural app checks. Linux bundle `targets` add `appimage` (and `deb` as a build convenience only); the macOS `app`/`dmg` path is unchanged.

## Decision 6 — The inherited flagship is the hard gate (daemon-side); the app-observes-it is the capstone

Phase-9 deferred the **Linux youki→LM Studio brokered flagship** to here as a hard acceptance gate. It is *daemon-side* (Claude Code in a youki sandbox → daemon → LM Studio; the app is only an observer), so it is **front-loaded and discharged first** (a gated e2e on the x86_64 devbox with LM Studio headless), independent of and de-risking the app track. The **capstone** is then the app *observing* it on Linux: onboarding detects LM Studio (and the oMLX card degrades cleanly — oMLX is Apple-Silicon-only), the pool renders, the `route.decided` feed shows the brokered request, and the **terminal pane** (xterm over PTY attach) attaches to the Claude Code sandbox — the full "UI/backends e2e on Linux." The PTY/terminal path is **devbox-proven, not hosted-CI** (the phase-8 devpts+landlock substrate works on the devbox kernel but not hosted rootless runners — phase-9's `future/0052`), so that proof is devbox-gated; no new substrate work here.

## Decision 7 — Scope discipline (what stays out)

**Flatpak** (the rootless-container daemon can't live in its sandbox — recorded non-goal). No Snap/AUR/Windows; `deb` is a build convenience, not a distribution target. No change to the daemon, sandbox transport, routing, credentials, the endpoint, or audit kinds (stays **43**) — a *client-and-packaging* phase. No new app features beyond what Linux requires (panes reused). The `future/0052` rootless-hosted-CI PTY substrate fix is **not** in scope (the terminal pane is devbox-proven). The `future/0027` calibrator and the `future/0028` standalone-`proxd` split stay deferred. Mesh remains the phase after — and decision 3's seam is its on-ramp.
