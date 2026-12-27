# owed/release-readiness/t6/07 — One VM that cannot be stopped keeps every Windows start degraded
> **Status:** Owed
> **Kind:** defect
> **Severity:** minor
> **Owed-because:** second-opinion
> **Blocking:** After 1.0 (operator ruling rr-t6-07-gate-1).
> **Filed:** 2026-12-21 — the review of PR #989, finding 3; number assigned by the orchestrator

## The gap

`reconcile_at_startup` (`crates/proxenos-sandbox/src/backend/native_windows_vm.rs`) asks the helper to
stop every Windows VM that an active row names. It is all or nothing: if one stop still fails after
three tries, or the whole pass takes over 20 s, every Windows row stays ACTIVE, none is orphaned, and the
sweep that removes stale access entries from harness images is skipped.

Keeping rows ACTIVE protects a VM that may still run. Starting anyway, after a few tries, was made for a
helper that is not up yet, which a later start repairs. Since PR #989 the helper answers a stop that HCS
does not confirm with an error, so one VM whose terminate keeps failing degrades every proxd start until
the helper restarts, and keeps the rows of VMs that did stop. Before, the helper answered that such a VM
had stopped, and the start was not degraded.

Read from the code, not reproduced.

## Bounds

- proxd starts, with one WARN that names every row it kept.
- A destroy of a kept sandbox asks for its stop again. One whose VM the pass did stop then closes,
  since neither the helper nor Windows knows that VM any more.
- A terminate failing on a running VM is on record only after a restart of `vmcompute`
  (`owed/release-readiness/t6/08`, fixed since). One case of it is left: when the helper restarts after
  that too, it refuses the VM, so the starts stay degraded until that VM ends.
- Since #1117: when the handle of a VM that the helper holds is dead and Windows does not list the VM, a
  stop asks for a second list after 3 s. The stops go one after the other, so about seven such VMs use
  up the pass's 20 s and degrade that start, though none of them runs. The helper forgets each one it
  finds gone, so a later start gets through. Read from the code, not reproduced.
- 2026-12-27: the operator looked at the date again on these facts; it stays after 1.0.
- `owed/release-readiness/t6/06` is the same VM without a row: this pass never sees it.

## Candidate fix

Orphan the rows whose own stop was confirmed, and keep only the rest ACTIVE and in the degraded set. The
image sweep then runs for every image but those of the kept rows. The rule is deliberate and has its own
tests, so this is a design change to rule on first, not a patch.
