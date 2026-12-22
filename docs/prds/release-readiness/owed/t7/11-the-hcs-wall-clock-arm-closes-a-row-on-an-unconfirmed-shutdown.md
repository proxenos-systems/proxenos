# owed/release-readiness/t7/11 — The HCS wall-clock arm closes a row on an unconfirmed shutdown
> **Status:** Fixed
> **Kind:** defect
> **Severity:** minor
> **Owed-because:** later-phase
> **Filed:** 2026-10-20 — the harness-image build's adversarial plan read (finding F-2), filed on the operator's D17 ruling the same day (paraphrased: file it owed; the build stops the image lock and ACE from following it)
> **Fixed:** 2bdee031 (2026-10-21) — shipped crates/proxenos-sandbox/src/backend/windows_uvm_supervisor_task.rs::enforce_wall_clock; deviation the supervisor WARNs on every unconfirmed attempt, not once as the candidate said, and the splice run fails at the test's first case (a refused stop), so the closed-pipe and connect-failure cases are asserted by the test but not shown to discriminate on their own; pin proxenos-sandbox::an_unconfirmed_hcs_wall_clock_stop_keeps_the_sandbox_active; run 20261222-033450Z-31188-000000 MET 0/1; applies when the HCS backend on Windows stops a sandbox at its wall-clock limit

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

## Fixed in code (2026-10-21), proved 2026-12-21

Re-read at main 024850cb by the owed triage's verify lane, which kept the item Owed on 2026-11-17
until its proof had run on mjolnir (the arbiter). That proof is below.

- **The fix:** 2bdee031 (2026-10-21), which also resolved future/0118.
  - `crates/proxenos-sandbox/src/backend/windows_uvm_supervisor_task.rs`: a failed `shutdown_uvm`
    returns `Enforcement::Unconfirmed` before any walk-back or row close.
  - The supervisor loop WARNs and retries on a backoff. That is a WARN per attempt, not once as the
    candidate said: a deviation to state at the close.
- **The pin:** `backend::native_windows_vm::tests::an_unconfirmed_hcs_wall_clock_stop_keeps_the_sandbox_active`
  (`native_windows_vm.rs`, from :4031).
  - It covers three failures: a refusal, a close without a reply and a connect failure. Each keeps
    the row ACTIVE with its entry, attribution, nonce, egress and image lock, and records no
    terminal event. A confirmed retry then releases the sandbox once (`WallClockExceeded`).
  - It is `#[cfg(target_os = "windows")]`, so it runs in CI's Windows lane and on a Windows seat,
    and never on mac-dev or odin. Its splice run is below.
- **The proof (2026-12-21, PR #996's cited batch):** on mjolnir without admin rights, at
  `8ac9246858584c6308a7def176792fb909a88e2a`, suite `discriminate-package`. The predictions were
  frozen before the run.
  - Control, unspliced: `20261222-033447Z-18528-000000`, VIOLATED, 1 run, 1 passed.
  - The splice, in which the wall-clock arm ignores the helper's error:
    `20261222-033450Z-31188-000000`, MET, 1 run, 1 failed, at `native_windows_vm.rs:3697:41`, "no
    shutdown request: the supervisor must retry an unconfirmed stop". That is a timeout: the
    supervisor closed the row after the first refusal, so the 20 s wait for a second request ended
    with none.
  - The box's source tree has no `.git`, so its run records name no commit. That it was this head
    rests on the hash of the source archive (`b521f48e3f9a9df66433ae2c8553fadbffb7732c618178e98d3b01397a962f13`),
    which the script checked and its log shows.
