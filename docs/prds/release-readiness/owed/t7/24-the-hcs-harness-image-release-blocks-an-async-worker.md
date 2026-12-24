# owed/release-readiness/t7/24 — The HCS harness image's release blocks an async worker
> **Status:** Owed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** fix-optimization
> **Blocking:** after 1.0: On a Windows seat with slow file work (antivirus, a contended or
> network volume), releasing a harness image blocks one tokio worker, and every task on it, for
> the release's length, and on the gated paths keeps a concurrent destroy parked. Nothing slow has
> been measured. The release is still inline in `Drop`
> (`crates/proxenos-sandbox/src/backend/native_windows_vm.rs:273-300`); the item asks for a design
> decision first (rr-owed-bulk-1117-1).
> **Filed:** 2026-10-21 — PR #710's review rounds (the delta review found it; a fix built in the same PR was reverted after the xhigh re-review, on the operator's ruling the same day, paraphrased: revert it and owe the whole gap)

## The gap

Releasing a sandbox's harness image means dropping its `HarnessImageHold`
(`crates/proxenos-sandbox/src/backend/native_windows_vm.rs`, `impl Drop for HarnessImageHold`).
proxd revokes the per-VM ACE and unlocks and closes the VHDX. For an image this launch created and
never started, it also runs `ImageLock::delete`: file information, unlock, close, an exclusive
reopen, an identity check and the delete. All of this is blocking Win32 file work, and every
release path runs it inline on a tokio worker thread:

- `close_uvm` (destroy()'s path), after the confirmed shutdown, under the sandbox's `ExitGate`;
- the wall-clock arm's confirmed stop (`windows_uvm_supervisor_task.rs`, `enforce_wall_clock`),
  under the gate;
- `stop_after_failed_create` and its `stop_until_confirmed`, on the confirmed stop. This is the
  heaviest path: a failed create's never-started image is deleted;
- create's early error returns after the hold is taken, where the hold drops with the frame.

A slow revoke, close or delete (antivirus, a contended or network volume) blocks that worker for
its length, and with it every task scheduled on it. On the two gated paths it also keeps a
concurrent `destroy()` or supervisor attempt on the same sandbox parked.

The rule it sits under: CLAUDE.md's `ExitGate` scope bullet. Backend-specific awaited cleanup
stays inside the gate, including Windows helper shutdown (`docs/future/0090`).

## Bounds

- Bounded by the file operations' own latency; nothing waits on the guest or the helper.
- The daemon-wide `active_vms` write guard is not held across the release (PR #710, `0a214cce`).
- Nothing is measured: no slow release has been seen on mjolnir.

## What was tried, and why it was reverted

PR #710 first moved the two gated call sites into a `spawn_blocking` helper (`8a9ab803`). The xhigh
re-review found four problems with it:

1. An await point between `close_uvm`'s claim and its aborts. A cancelled destroy then left the
   accept loop parked and the state unwalked, with the row ACTIVE until reconcile.
2. The pin went through the helper, not the call sites, so reverting either call site stayed green.
3. A panic in the release no longer unwound destroy before the row was marked.
4. The heaviest paths (settle, create's error returns) were untouched: the fix sat at the wrong
   depth.

It was reverted, so the paths above are exactly as on main.

## The design question (decide before building)

- **Where:** off-worker at the `Drop` level (one place, every path, but `Drop` cannot await) or per
  path (an async release every owner awaits, with create's error returns restructured to reach it).
- **When:** must the release finish before the gate is released and the row closes? If so, the
  gate stays held for its length, and only the worker is freed. If not, it may complete after: a
  relaunch that finds the image still locked is refused "in use", which is safe.
- **Cancel safety:** no await may sit between a cleanup owner's claim and its task aborts and
  walk-back. A panic in the release must keep today's outcome (the row is not marked as if
  released).
- **Pins:** through each real call site, with a witness that an inline release fails, e.g. the
  longest gap of a sibling ticker on a current-thread runtime under a slowed release.

## Candidate fix (unverified)

A per-path `async fn release` that all four owners await, placed after the aborts and the
walk-back. A panic is resumed, and a pre-start cancel is silent. Each call site gets a max-gap pin,
plus a test-only release delay that is a no-op at zero.
