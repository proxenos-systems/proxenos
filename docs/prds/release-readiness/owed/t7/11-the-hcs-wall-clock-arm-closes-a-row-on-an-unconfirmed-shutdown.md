# owed/release-readiness/t7/11 — The HCS wall-clock arm closes a row on an unconfirmed shutdown
> **Status:** Owed
> **Kind:** defect
> **Severity:** minor
> **Owed-because:** later-phase
> **Filed:** 2026-10-20 — the harness-image build's adversarial plan read (finding F-2), filed on the operator's D17 ruling the same day (paraphrased: file it owed; the build stops the image lock and ACE from following it)

## The gap

The Windows HCS supervisor's wall-clock arm asks the helper to shut the UVM down and ignores the
result (`crates/proxenos-sandbox/src/backend/windows_uvm_supervisor_task.rs:143`), then walks back
the sandbox's state and closes its row as `WallClockExceeded`. A failed shutdown is not an
observation: the UVM may still run while its row says terminated. CLAUDE.md's termination
invariant names `destroy()` and the native-Linux wall-clock arm as observation-based; the HCS arm
is outside its letter, so this is a coverage gap rather than a breach.

## Bounds

- Needs the helper's shutdown to fail at the wall clock (helper down, or HCS refusing).
- Reconcile at the next start shuts helper-owned survivors down before orphaning.
- The harness-image build (PR A) already keeps the image's lock and the per-VM ACE held until an
  observed stop, so a closed-but-live row cannot hand the image to a second VM.

## Candidate fix (unverified)

Keep the row ACTIVE on a failed shutdown and retry (the `destroy()` shape), WARN once.
