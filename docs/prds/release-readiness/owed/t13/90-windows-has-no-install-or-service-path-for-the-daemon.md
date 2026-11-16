# owed/release-readiness/t13/90 — Windows has no install or service path for the daemon

> **Status:** Owed
> **Kind:** limitation
> **Owed-because:** later-phase
> **Blocking:** Nothing for this beta (it has no Windows testers). Due before any Windows tester
> is admitted to a mesh, with its own plan. Not a condition of the outside-onboarding hold
> (operator ruling rr-windows-join-1, 2026-11-13).
> **Filed:** 2026-11-13 — proxenos-cf, on the operator's ruling rr-windows-join-1 (relayed by
> rr-arbiter-session; the gap was a residual in the join-ceremony design); number assigned by
> proxenos-cf

## The gap

A person on macOS or Linux gets the daemon installed and kept running by a shipped path; a
person on Windows does not. Read at origin/main `7fb7e168` (search and the cited lines, not a
full read):

- **The desktop app bundles `proxd` for macOS and Linux only.** The bundled daemon is a Tauri
  sidecar built and triple-suffixed by the macOS DMG script (`app/src-tauri/.gitignore` :1-3); the
  Linux path resolves it under an AppImage (`app/src-tauri/src/systemd.rs` :153-157); the bundle
  targets are the macOS app (`app/src-tauri/tauri.conf.json` :26). No Windows installer or
  service registration exists.
- **The selfhost tool refuses Windows** (`tools/selfhost/selfhost` :239-243: "selfhost supports
  macOS and Linux").
- **Today's Windows seats are built by hand:** a seat directory with a Windows `proxd` bundle,
  `run-seat.ps1` / `stop-seat.ps1`, and an S4U scheduled task whose runner loop restarts the
  daemon and sets `PROXENOS_SKIP_BACKEND_DOCTOR=1` because S4U has no DPAPI
  (`tools/fleet/test-mesh.md` :100-112).
- **This beta has no Windows testers** (`docs/beta/README.md` :50 at
  `origin/release-readiness/beta-2` `0b80ceda`).

The join-ceremony design builds and tests its join step on Windows too; what it cannot give a
Windows person is the install and the service that keeps the daemon up, which it records as a
residual (its PRD on the join design branch: §Three plans, item 1; §Deferrals;
§Size). The outside-onboarding hold's end point (rr-compose-q8-3) is unchanged by this item.

## What is owed

A Windows install and service path for the daemon, planned first (its own plan with a Warrant:
the installer's form, the service account and its custody of the state dir under the Windows
custody invariant, the DPAPI question the S4U runner works around today, signing, and update),
then built and tested. Close when a Windows tester can install, start, update and remove the
daemon without a hand-built task, shown on a Windows machine with the join step from the
join-ceremony design.

## Related

- `owed/release-readiness/t13/83`: adding a member without its private keys (the hold it carries).
- The join-ceremony design PRD (its Windows residual).
