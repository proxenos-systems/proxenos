# owed/release-readiness/t7/12 — the Windows daemon end to end falls through to a live seat
> **Status:** Owed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** cost
> **Blocking:** after 1.0: Nothing for a product user. A developer who opts into the Windows
> daemon e2e (`PROXENOS_RUN_WINDOWS_DAEMON_E2E=1`) on a host whose live seat serves the default
> pipe gets the test's session, sandbox and exec written into that seat's store and audit chain,
> which cannot be removed; the test then fails. `connect_with_retry` still dials
> `default_pipe_name()` unchecked
> (`crates/proxenos-daemon/tests/integration/windows_daemon_e2e.rs:909-924`)
> (rr-owed-bulk-1117-1).
> **Filed:** 2026-10-20 — release-readiness exec-lifecycle builder (the t13/03 Windows end to end on mjolnir; the coordinator routed it here as its own item the same day)

## The gap

`windows_daemon_e2e` (`crates/proxenos-daemon/tests/integration/windows_daemon_e2e.rs`)
starts its own proxd with a fresh state dir, then connects its client to
the default pipe, `\\.\pipe\proxenos` (`connect_with_retry`, via
`default_pipe_name`). Neither step checks that the pipe is free first.
On a host where a live seat's proxd already serves that pipe, the test's
proxd fails to bind it ("Access is denied", os error 5) and exits. The
client then connects to the live seat instead, and the test runs its
session, capabilities and sandbox there. Its assertions fail, but only
after those rows are written to the seat's store and audit chain.

## Bounds

- Measured once, on mjolnir, 2026-10-20 (dated paraphrase): the t13/03
  killed-CLI test, run from the console while the seat's proxd held the
  pipe, opened one session on the live seat, created one sandbox there
  (1 GiB, a 120 s wall; its VM exited at that wall within about two
  minutes), ran `sleep 120` through the CLI and killed the CLI. The rows
  stay in the seat's store and audit chain. Nothing else on the seat was
  touched. A rerun with the seat paused passed.
- Needs a live proxd for the same user on the same host, serving the
  default pipe. The CI Windows runner has no seat; mjolnir has one.
- Grants nothing the operator did not already hold: the test runs as the
  seat's own user, which the seat admits as its owner.

## Candidate fixes (unverified)

- The harness refuses to start while `\\.\pipe\proxenos` is served,
  naming the process that holds it. The wrapper that paused the seat for
  the passing rerun checked exactly this before running.
- Or the harness gives its proxd and client a per-run pipe name, if proxd
  gains a pipe-name option; this needs a daemon change, not only a test
  change.
