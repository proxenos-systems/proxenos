# future/0272 — The Windows dead-man's startup trigger and its late changes are unproven

> **Status:** Open
> **Kind:** limitation
> **Blocking:** Not blocking the house fleet, which flips no Windows seat
> (the gortyn/phase-8 PRD's decision 9 as re-amended, 2026-10-15). It
> blocks any Windows seat's loopback flip: runbook §4b's dead-man has
> reverted a throwaway generation on its T+N trigger, but its at-startup
> trigger has never fired on a box, and two late changes to the script have
> no discrimination proof. An operator who flips first relies on a reboot
> path nobody has seen work.
> **Trigger:** before any Windows seat flips under runbook §4b; or the next
> change to `tools/gortyn-m24/loopback-sshd-windows.ps1`.
> **Related:** the gortyn/phase-8 PRD's P8-25 (its close text: PARTLY MET)
> and decision 9 as re-amended; runbook §4b; `results/transcripts/M8.4-mjolnir.txt`
> §6 (the T+N firing).

## What is proven

On mjolnir, 2026-10-15 (M8.4 §6): a throwaway generation armed at the
console was reverted by its T+N trigger one second after its time:
`REVERTED … listen=wildcard`, `sshd_config` back to the recorded sha256,
the task gone. The script's self-test passes on the seat (49 checks, Windows
PowerShell 5.1), and splices against the pre-review bytes discriminate the
ownership claim, the decision file and the arm-owner checks.

## What is not

- **The at-startup trigger, live.** P8-25's pin asks for one deliberate
  firing of EACH trigger. The startup firing was planned as R2 (`deadman`,
  `arm`, reboot) and was not run: the flip it was to precede was ruled out.
  It cuts the seat's inference and needs someone at the console to log in
  after the reboot.
- **A discrimination proof for two late changes.** The review rounds on #655
  changed the orphan-task sweep (a revert with no current generation removes
  every non-current task, re-checking `current`) and removed the firewall
  rule's recording and restore (`4cf94993`). The self-test's PASS lines name
  both, but no splice ran at the final bytes, so nothing shows those checks
  fail when the behaviour breaks.

## What closes it

On the seat to be flipped, before its flip: splice each change on a copy of
the script (the sweep skipping its `current` re-check; the sweep removing
only one task; a rule read or write reintroduced) and observe the self-test
red, then green on the restored bytes; then run R2 on a throwaway generation
and record its `REVERTED` line from the startup callback.

R2 alone is not enough. Its reboot follows a COMPLETED arm, so the startup
callback finds `armed-<G>` and returns from the arm-owner wait before any
CIM call. Run a reboot-mid-arm variant too (gortyn/phase-8 review W59): a
throwaway generation whose `arming-<G>` holds an `arm …` record with no
`armed-<G>` when the box reboots. Its startup callback must read the recorded
arm owner dead (the boot id differs, or the boot-time CIM read fails) and
revert. Record the `arm owner (…) is gone without armed-<G>` line, the
`REVERTED` line, and the task's last run result from Task Scheduler's history.
This is the path where a boot-time CIM failure used to kill the callback
before its decision (the review fix makes such a failure read "owner dead").
