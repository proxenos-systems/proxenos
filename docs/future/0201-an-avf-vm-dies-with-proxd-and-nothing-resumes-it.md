# future/0201 — an AVF VM dies with proxd, and nothing resumes it

> **Status:** Open
> **Kind:** limitation
> **Blocking:** Not blocking; the restart is recorded honestly. AVF VMs live in proxd's process, so a
> proxd restart (an update, a crash, `launchctl kickstart`) ends every running macOS sandbox. The files
> on its mounts survive, and a relaunch finds them; the work in flight does not, and no surface
> offers to relaunch.
> **Trigger:** a durable-sandbox design (with future/0073, 0143, 0019), or a proxd update policy that
> restarts seats while work runs.
> **Related:** [future/0073](0073-session-bound-network-policy-outlives-nothing.md),
> [future/0175](0175-a-session-bound-capability-outlives-a-daemon-crash.md),
> [future/0197](0197-the-app-does-not-reconnect-after-a-proxd-restart.md);
> `docs/prds/gortyn/results/hermes-daily.md` §S4 event 6.

## What was measured

hermes-daily S4, 2026-10-04, mac-dev (0.28.2), Hermes running a cargo-mutants pass:
`launchctl kickstart -k` of proxd. proxd shut down cleanly, launchd restarted it 5 s later, and it was
`ready` 18.7 s after the kill, about 12 s of that re-verifying the whole audit chain (844,514 entries).
- The VM died with proxd. Startup reconcile recorded it: `orphaned_terminated=1`,
  `sandbox.orphan_reconciled reason=daemon_restart`, no row left active (`hermes-daily-s4-events.txt`).
- The launch CLI exited at once (`destroyed false`, `cleanup_error "send SandboxDestroy"`). Hermes's
  sessions stayed open with no sign they had died.
- A relaunch 9 s after `ready` found the toolchain, the 1.5 GB cargo registry, Hermes's sessions and
  panoptest's run store. The mutants run started over.

## What a resume would need

Not designed here. The facts it would start from: the VM is in-process on AVF (on Linux the
Firecracker VMM is a separate process, and reconcile orphans every restart survivor); the sandbox's
capabilities were session-bound to a client that the restart also cut; and the harness has its own
resume (`hermes -c`, `/resume`), so "relaunch the same recipe with the same folders" may be most of
the value.
