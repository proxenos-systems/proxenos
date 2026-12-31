# owed/release-readiness/t7/18 — the app does not show the Linux sandbox posture
> **Status:** Fixed
> **Kind:** deferred-feature
> **Owed-because:** later-phase
> **Blocking:** Gate RELEASE (operator, 2026-12-28).
> **Filed:** 2026-10-21 — release-readiness 0278 (the operator's ruling on who installs the AppArmor profile, paraphrased: ship the profile with the AppImage, and file the posture on the status read as owed)
> **Fixed:** 9a37b0f2d and 36fb4bf87 (2026-12-31) — shipped
> crates/proxenos-kernel/src/dispatch/mod.rs::sandbox_unavailable_reason; deviation the app takes the
> reason from the ping of its connect and keeps it for that connection, because proxd looks only once, and it shows it
> in Setup and not in the Status view; pin
> crates/proxenos-kernel::a_ping_carries_the_reason_only_when_there_is_one; run
> 20261231-092628Z-48314-000000 MET 0/1; applies when proxd runs on Linux and found at its start that no micro-VM can start

## The gap (before the fix)

A Linux AppImage user does not see that their machine cannot run the micro-VM,
or why, until a launch fails. Since ADR 0039 (2026-12-27) that machine has no
sandbox at all. `proxenos-doctor virtualization` prints the reason, but the
doctor is not in the AppImage (only `proxd` is bundled,
`scripts/build-app-appimage-linux.sh`), and proxd's startup line (`firecracker
(micro-VM) tier ABSENT`) is only in proxd's own journal.

As filed, the item was about the container tier's AppArmor caveat (measured on
Ubuntu 26.04.1, 2026-10-21: `results/transcripts/T7h/`). That tier is gone.

## The fix (plan first)

proxd reports its sandbox posture on the status read the app already polls:
whether the micro-VM tier is offered, and if not, the reason. The
app shows it where it shows the daemon's status. A status field is wire: it
needs the plan template's Warrant line, and the field set is a design question.

## What shipped

- `PingResponse.sandbox_unavailable_reason`: the text that proxd logs at its start and that a create's refusal
  carries. Absent means that a sandbox can start, or that this proxd does not say.
- Setup shows it under "Connected", and its last step says that no agent can start yet. The Sandboxes page has one line
  that points to Setup and opens it.

## Bounds

- proxd looks once, when it starts. macOS and Windows never set the field.
- How the two pages look is covered by no test in the repository. They were seen in a headless browser with a stand-in
  for the app core, not on a Linux desktop.
- Three planted faults, each caught (MET), passed/failed:
  - an empty text is sent where there is no reason: `20261231-092628Z-48314-000000` 0/1;
  - the reason is not sent: `20261231-092631Z-50903-000000` 0/1;
  - the app core drops the reason when it connects: `20261231-092635Z-53267-000000` 0/1.
- That proxd itself hands the reason to the kernel is tested on Linux only
  (`crates/proxenos-daemon/tests/integration/e2e.rs`).

## Not chosen

Bundling `proxenos-doctor` in the AppImage: a second binary in the bundle
contents (a normative headline), awkward to run from an AppImage, and still
read only after the user thinks to run it.
