# Self-hosted Windows CI runner (baldur)

The Windows sibling of [`self-hosted-ci-runner.md`](self-hosted-ci-runner.md)
(frigg) and [`self-hosted-ci-runner-macos.md`](self-hosted-ci-runner-macos.md)
(fulla) — read those first; the caching design, trust reasoning, and
go-public posture carry over and are not restated. This doc records only
the Windows deltas and the M6 rollout ledger. Provisioning lives in
homelab-iac (`scripts/provision-windows-runner.sh` — the fulla shell
vehicle); the hardening-spec references (§3.x principles, §4.1 labels,
§4.3 containment, §4.4 bootstrap assertions, §5.1 the Windows test lane)
are to the operator's runner hardening spec. The governing spec item is
**§5.1 — "Execute Windows tests automatically"**, the audit's critical
gap: before this lane, no Windows test had ever executed in CI.

## Decision

- **Exactly one CI job moves: `windows`** (the gate lane), and it CHANGES
  SHAPE when routed: hosted it stays the byzantion/7.3 check/clippy
  tripwire (§5.1.6, prover excluded — no libz3 on the hosted image);
  self-hosted it runs the FULL hermetic gate — clippy WITH
  `proxenos-prover` (z3 5.1.0 provisioned; §5.1.2 says the exclusion may
  never be silent), `cargo nextest run --workspace --profile ci`,
  doctests, rustdoc. **Execution truth for hermetic `cfg(windows)` tests
  is this lane once routed — no longer the Mjolnir dev box** (the §5.1
  acceptance line; Mjolnir remains the interactive dev/fleet seat). The
  bundle producer `proxd-artifact-windows` stays HOSTED permanently under
  the same trust reasoning as both sibling producers.
- **`vars.WINDOWS_RUNNER`** is the one-second failover lever — a JSON
  label **array** (`["self-hosted","proxenos-ci","windows","x64"]`), the
  MACOS_RUNNER idiom for the same reasons. Unset ⇒ hosted
  `windows-latest`.
- **Labels are capabilities, never hostnames** (§3.4/§4.1):
  `self-hosted, proxenos-ci, windows, x64` — plus **`hcs`, claimed ONLY
  on a recorded selftest verdict** (the avf precedent). Availability
  (vmcompute running, computecore.dll present) never claims the label;
  the bootstrap assertions check availability, the
  `runner-selftest-windows.yml` `hcs` dispatch records the verdict.
- **The elevation split is the novel mechanism** (hardening §87: an
  unprivileged runner account plus a narrowly scoped installed mechanism
  for privileged lifecycle operations): the Actions service runs
  UNELEVATED as `NT AUTHORITY\NETWORK SERVICE` — PR code never holds an
  admin token, and the bootstrap assertions FAIL default mode on an
  elevated session (proven the other way around on baldur's elevated SSH
  session, 2026-08-22). `HcsCreateComputeSystem` needs a high-integrity
  token, so live HCS proof goes through ONE pre-provisioned on-demand
  scheduled task (`proxenos-hcs-selftest`, SYSTEM, RunLevel Highest)
  whose committed body executes only the reviewed
  `runner-bootstrap-assert-windows.ps1 -Hcs` from a main-ref checkout
  against binaries the unelevated workflow built (path-containment
  enforced task-side; non-main dispatches refused workflow-side; built
  unelevated so `target/` never gains SYSTEM-owned files).
- **A warm in-tree `target/`** as the single caching mechanism — the
  frigg/fulla trust-domain argument, producer separation unchanged.
- **Bootstrap assertions every self-hosted run**
  (`scripts/runner-bootstrap-assert-windows.ps1`, §4.4/§3.3): platform
  pins (AMD64, build 26200), rustup channel vs `rust-toolchain.toml`,
  MSVC link.exe, protoc floor, the three z3 artifacts +
  `Z3_SYS_Z3_HEADER`, cargo-nextest/git/bash, vmcompute posture, disk
  floors, credential ABSENCE, and the elevation posture in both
  directions. A capability the box lost fails the job loudly; nothing
  green-by-skips.

## §5.1.1 test inventory (the three classes)

- **Hermetic Windows** — everything `cargo nextest run --workspace` runs
  with the live opt-in envs unset: the cfg(windows) unit + integration
  surface (ipc named pipes/`windows_seam` gates off, store locks, hcs
  pure modules, kernel dispatch, …). Runs on every routed PR/main push.
- **Live HCS/UVM** — env-gated, selftest-only (never the gate lane):
  `native_windows_vm::*` (`PROXENOS_RUN_WINDOWS_HCS_TESTS` + staged
  `PROXENOS_WINDOWS_GUEST_KERNEL`/`_ROOTDISK`; parity-armed in the
  selftest) and `windows_daemon_e2e::*` (`PROXENOS_RUN_WINDOWS_DAEMON_E2E`;
  the recipe-launch arm additionally `PROXENOS_LIVE_INTERNET_TESTS`).
  The brokered-flagship test needs a host LM Studio and stays a
  Mjolnir-manual concern (`--skip`ped in the selftest, so its self-skip
  marker can never masquerade as a silent skip).
- **Unsupported on Windows** — the Unix-only suites are `#![cfg(unix)]`
  or cfg-gated at the module list and never compile here; the linux/macos
  lanes own them.

## Credential posture (the empty deviation ledger)

CI-only, like fulla. The box holds exactly two secrets-adjacent things:
the Actions runner registration (minted on the control node, spent
immediately, never a resident PAT) and its own SSH host keys. Asserted
ABSENT on every run: `gh` + any gh credentials file (no gh ⇒ no PAT),
Bitwarden (app + CLI), private keys under `~\.ssh`, cloud credential
dirs. No signing identity exists on Windows at all (dev bundles are
unsigned; the macOS seat-signing pattern has no Windows analog yet). The
runner service account is `NT AUTHORITY\NETWORK SERVICE` — the "no
passwordless sudo" analog is the both-directions elevation assert.

## Divergences from the hosted windows job

Hosted-only (guarded on `runner.environment`): `Swatinem/rust-cache`,
the protoc install, and the prover-excluded clippy. Self-hosted gains:
the no-clean checkout + tree reset, the bootstrap assertions (AFTER the
rustup step — pin-bump ordering), full-workspace clippy, nextest,
doctests, rustdoc, and the §5.1 report step (executed / skipped /
live-gated counted separately). Every step carries an explicit shell:
baldur has no pwsh 7; `bash` comes from Git for Windows, provisioned.

## Known limits (accepted at M6)

- **No disk eviction timer** — the bootstrap disk floor (60 GB against a
  1.8 TB drive) is the only backstop; the iac sweep timer is a follow-on
  shared with fulla.
- **One runner serializes** PR windows jobs the hosted pool ran in
  parallel — measured at flip; the variable is the rollback.
- **OS drift is loud, not absorbed**: the build-number pin (26200) fails
  the lane on a feature update; a deliberate upgrade bumps the pin in the
  same change.
- **Wi-Fi addressing**: the UniFi .26 reservation tracks the Wi-Fi MAC;
  a wired move re-reserves against the Ethernet MAC
  (`04-42-1A-F0-AD-98`, recorded in the homelab-iac DNS comment).
- **`ci-cache-report.sh` does not run here** (bash `df` parsing is
  untested on Git-Bash); the disk floor covers the gap until the sweep
  timer lands.

## M6 rollout ledger

Each row independently revertible; none entered until the previous is
green.

| # | milestone | acceptance criterion | rollback |
|---|---|---|---|
| M6.0 | baldur day-0 + provisioned (homelab-iac `provision-windows-runner.sh`) — **DONE 2026-08-22**: OpenSSH + fleet key, VirtualMachinePlatform + vmcompute auto, toolchain under `C:\tools` (postconditions verified, idempotent re-run 8.7s), SYSTEM selftest task installed, credential sweep clean | assert default mode passes under a runner-equivalent session AND fails on an elevated one (proven: 23 ok + exactly the elevation failure over elevated SSH) | wipe the box |
| M6.1 | the integration PR merged (`infra/m6-windows-ci-lane`), `vars.WINDOWS_RUNNER` UNSET | CI green hosted proves every guard no-ops (the hosted lane is byte-for-byte the old tripwire); the next main push publishes `proxd-windows-x86_64`; `gh attestation verify` + per-platform resolver negative controls pass | revert the offending commit — the linux/macos lanes are untouched |
| M6.2 | runner registered (`--register`), var still unset | runner online; `runner-selftest-windows.yml` default green under the runner session; the `hcs` dispatch → the elevated-task verdict recorded (pass ⇒ `hcs` label via the runner-labels API; fail ⇒ M6 closes WITHOUT the label, cause named — the honest-close rule) | `config.sh remove` |
| M6.3 | selfhost Windows consumer (PR B) merged | Mjolnir completes update → rollback → promote against a real published bundle; negative controls refused | revert PR B |
| M6.4 | **FLIP** `vars.WINDOWS_RUNNER` | **kill criterion (written before the flip)**: the routed job runs clippy AND the full test gate, so the bound is absolute, not vs the 3m24s clippy-only hosted baseline — routed warm wall ≤ 30 min; no systematic queueing beyond ~15 min; wedged/offline ⇒ immediate unset (the required-check lane queues forever on a dead runner) | unset the var — instant, independent of the other levers |

Follow-ons, not M6: the recurring live-HCS CI job (§5.1.4's "second job
with stricter trust condition" — after the verdict + label, the avf-lane
precedent) · release.yml Windows bundle twin · scheduled runner-health ·
iac disk-sweep timer · guest-image byte-honesty (three platforms) ·
pwsh 7 if a step ever needs it.
