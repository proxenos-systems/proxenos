# owed/release-readiness/t13/223 — `sandbox attach --raw` has not run on Linux

> **Status:** Owed
> **Kind:** hardening
> **Owed-because:** cost
> **Blocking:** After 1.0 (operator, 2026-12-23, of `t13/148`, whose second half this is).
> **Filed:** 2026-12-27 — `owed/release-readiness/t13/148`, which closed with the Linux container (ADR 0039)

## The gap

PR #916 added `sandbox attach --raw`, and its live test ran on macOS only. The leg on Linux was
tried in a container sandbox and did not start (`t13/148`). That sandbox is gone; a micro-VM never
had the leg.

## Bounds

- The bytes take the same way through proxd and the client on both systems, and that way has unit
  and property tests (`crates/proxenos-test-client`).
- An attach without `--raw` runs live on the micro-VM (`live_fc_pty_attach_interactive_session`).

## Candidate fix

Run #916's byte tests against a Firecracker micro-VM, with the broken version of the call site that
the macOS leg has.
