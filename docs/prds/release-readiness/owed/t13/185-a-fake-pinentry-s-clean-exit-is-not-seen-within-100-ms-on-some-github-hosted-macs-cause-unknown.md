# owed/release-readiness/t13/185 — a fake pinentry's clean exit is not seen within 100 ms on some GitHub-hosted Macs, cause unknown

> **Status:** Owed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** cost
> **Blocking:** None (operator, 2026-12-22)
> **Filed:** 2026-12-22 — images, from the macos jobs of #1008 to #1011; number assigned by the orchestrator

## The gap

`pinentry_is_driven_over_assuan_and_only_a_d_line_is_a_pin` (`proxenos-factor`,
`crates/proxenos-factor/src/prompt_tests.rs`) failed on GitHub-hosted Macs with "killed before its
clean exit": the marker that its fake pinentry writes 0.03 s after `BYE` was missing when the helper
returned. The helper waits `FINISH_GRACE`, 100 ms, then kills. Either the fake was still running
and was killed, or it ended without its marker; the logs do not tell the two apart. Why is not known.

The test now sets its own grace of 10 s (#1012). That is a workaround for the open cause, not a fix of it:
the test no longer depends on 100 ms being enough on that machine, and no test times the shipped
100 ms.

## Bounds

- Six hosted `macos` jobs read on 2026-12-22 ran the test as it was; five of nine tries failed. Both tries failed in jobs 157464004793 (#1010; 0.123 s, 0.160 s) and 157471833156 (#1008; 0.126 s, 0.144 s). Job 157479328976 (#1010) failed the first (0.120 s) and passed the second (0.392 s). Three passed the first: 157478465952 (#1011; 0.476 s), 157496372926 (#1010's queue run; 0.396 s) and 157497780779 (#1009; 0.409 s). With the 10 s grace, 157501231456 (#1012) passed it in 0.410 s.
- A failed try stops at the first of the test's ten cases and a passing one runs them all, so the times do not show how long the exit took.
- `a_pinentry_that_never_exits_is_killed_after_the_grace` (#1012) stays green if `Assuan::finish` neither kills nor waits: the fake stops itself, so it writes no marker whether it was killed or left. With only the kill gone the test hangs. What ships does both.
- No test shows that the grace a test sets is the one used (#1012). If `pinentry` waited `FINISH_GRACE` whatever the field says, what ships would be the same and both tests would pass on a fast machine, but the clean-exit test would depend on 100 ms again.
- What ships is unchanged. A real pinentry that needs over 100 ms to exit is killed after its PIN has been read. The slowest real run measured took 42 ms, on Linux (`FINISH_GRACE`'s comment).

## Candidate fix

Unverified: a measurement first. On a GitHub-hosted Mac, time the fake's exit after `BYE` over many
runs, alone and beside the rest of the suite, and record its exit status, so that a late exit and an
exit without the marker read differently. It closes when the cause is named and either the shipped
100 ms is shown to be enough for a real pinentry or it is changed, with a test that pins the choice.

Two small test changes close the two gaps above. The fake records its process id when it starts, and
the test checks after `ask()` that no such process is left. The fake that exits cleanly takes 0.3 s
after `BYE` in place of 0.03 s, so a grace of 100 ms kills it every time.
