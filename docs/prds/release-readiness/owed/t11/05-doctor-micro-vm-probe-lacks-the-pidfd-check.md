# owed/release-readiness/t11/05 — proxenos-doctor's micro-VM probe lacks the pidfd check
> **Status:** Fixed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** later-phase
> **Filed:** 2026-10-26 — PR #762's delta review (run 40390160077, a summary finding on `crates/proxenos-doctor/src/main.rs:418`); arbiter ruling rr-t11-01-9 (D8); number claimed by proxenos-cf
> **Fixed:** PR #988 (2026-12-21) — shipped crates/proxenos-doctor/src/main.rs::pidfd_report: proxenos-doctor virtualization runs proxd's own pidfd check and prints a pidfd line, and a failure joins its FAIL list in proxd's words; deviation the one line in virtualization_linux that calls the check is not pinned, because it prints to stdout, and the answer is that of the shell the doctor runs in, not of proxd's systemd unit; pin crates/proxenos-doctor::the_pidfd_check_reports_its_line_and_its_failure, run 20261222-011431Z-3507766-000000 MET 0/1; applies when proxenos-doctor runs on Linux

## The gap

`proxenos-doctor`'s Linux `virtualization` arm (`virtualization_linux` in
`crates/proxenos-doctor/src/main.rs`) is a self-contained copy of the checks
that gate the micro-VM tier: `/dev/kvm` opens read-write, and the pinned
`firecracker` binary reports the pinned version line. It has no
`proxenos-sandbox` dependency, and it keeps its constants in lockstep by hand
(byzantion/8.1).

PR #762 gave the daemon's `tier_decision` a fourth prerequisite,
`probe_pidfd` (`pidfd_open` with `PIDFD_NONBLOCK`, Linux 5.10, and a
non-reaping `waitid(P_PIDFD)`). The doctor does not check it. On a host
without it (an older kernel, or a seccomp profile that blocks either call),
the doctor prints `OK:` for the micro-VM tier while the daemon's posture line
names the tier absent ("pidfd unavailable …") and VM-floor creates refuse
`unavailable`. The operator gets contradictory diagnostics, and the doctor
never names the fix.

## Bounds

- Diagnostics only: the daemon's own decision is correct, and create refuses
  typed. Nothing runs on a host the daemon judged unfit.
- The posture line already names the missing prerequisite.

## Candidate fixes

- Add the same check to `virtualization_linux`: open a non-blocking pidfd on
  the doctor's own pid and peek it with a non-reaping `waitid`, failing with
  `probe_pidfd`'s remediation text. That wires `rustix`, an already-registered
  workspace dependency, into `proxenos-doctor`, and adds a test that the arm
  names the failure.
- Keep it in lockstep with t11/04's widening of `probe_pidfd`, if that lands
  first.
