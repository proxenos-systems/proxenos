# owed/release-readiness/t7/12 — the Windows daemon end to end falls through to a live seat
> **Status:** Owed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** cost
> **Blocking:** after 1.0: Nothing for a product user. The fix is in the tests (PR #994) and has not
> run on Windows. Until it has, a developer who opts into the Windows daemon e2e
> (`PROXENOS_RUN_WINDOWS_DAEMON_E2E=1`) on a host with a live seat has no run that shows the test
> stays off that seat (after 1.0: rr-owed-bulk-1117-1; reason updated 2026-12-21 for PR #994).
> **Filed:** 2026-10-20 — release-readiness exec-lifecycle builder (the t13/03 Windows end to end on mjolnir; the coordinator routed it here as its own item the same day)

## The gap

Until PR #994, `windows_daemon_e2e` (`crates/proxenos-daemon/tests/integration/windows_daemon_e2e.rs`)
started its own proxd with a fresh state dir, then connected its client to the default pipe,
`\\.\pipe\proxenos`. Neither step checked that the pipe was free. On a host where a live seat's
proxd already served that pipe, the test's proxd failed to bind it ("Access is denied", os error 5)
and exited. The client then connected to the live seat, and the test ran its session, capabilities
and sandbox there. Its assertions failed, but only after those rows were written to the seat's
store and audit chain.

## What shipped

PR #994, test code only. Each run gives its proxd a pipe name of its own, through the test-only
`PROXENOS_TEST_PIPE_NAME` that proxd has read since gortyn/8.3. The client dials that name, and the
killed-CLI test passes it to its CLI with `--pipe`. Nothing in the file dials the default pipe any
more. If a proxd without that seam were used, the client would find no pipe and the test would fail,
with nothing written to a seat.

The tests also fail now when their own HCS helper exits within its first second. Before, proxd could
use the installed helper service instead, and a test could pass without the helper it built.

## What is owed

A run of `windows_daemon_e2e` on Windows beside a live seat that serves the default pipe. It passes,
and the seat's store and audit chain hold no row from it. No run and no splice shows this yet: CI
compiles these tests and does not run them.

## Bounds

- Measured once, on mjolnir, 2026-10-20 (dated paraphrase): the t13/03
  killed-CLI test, run from the console while the seat's proxd held the
  pipe, opened one session on the live seat, created one sandbox there
  (1 GiB, a 120 s wall; its VM exited at that wall within about two
  minutes), ran `sleep 120` through the CLI and killed the CLI. The rows
  stay in the seat's store and audit chain. Nothing else on the seat was
  touched. A rerun with the seat paused passed.
- The CI Windows runner sets no opt-in for these tests; mjolnir has a seat.
- Grants nothing the operator did not already hold: the test runs as the
  seat's own user, which the seat admits as its owner.
- The helper check looks once, after one second. A helper that starts slower than that and then
  cannot bind its pipe is still missed where the installed helper service runs. On such a host, set
  `PROXENOS_E2E_USE_INSTALLED_HELPER=1`, or stop that service first. The Windows run should read the
  helper's own output for a failed bind.
