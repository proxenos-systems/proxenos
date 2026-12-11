# owed/release-readiness/t13/147 — The attach relay stalls on a 1 MiB full-duplex echo

> **Status:** Fixed
> **Kind:** defect
> **Severity:** moderate
> **Owed-because:** cost
> **Filed:** 2026-12-09 — the test-client-raw lane (feat/test-client-raw, #916), from its live AVF rehearsal (rr-916-answers-1); number assigned by the orchestrator
> **Fixed:** PR #925 (2026-12-09) — shipped crates/proxenos-test-client/src/attach_relay.rs::relay; deviation `--raw` is not stall-free: in the final live run it stalled 1 of 3 at 1 MiB and plain mode 3 of 3, a daemon-side stall that owed/release-readiness/t13/151 holds (traced for plain, inferred for `--raw`); pin crates/proxenos-test-client/src/attach_relay.rs::p1_a_1_mib_echo_completes; run 20261210-040117Z-19657-000000 MET 0/2; applies when always

## The gap

`proxenos-test-client sandbox attach` stalls when a sandboxed program echoes its input back while
the client still sends it: at 1 MiB (main's client too), sometimes at 256 KiB. Uncited AVF runs
before 2026-12-09 14:00 PST (a throwaway daemon, `head -c N` in the guest, input sent at once):

- Main's plain `attach` (no flags), on printable input: 16 KiB passed 3 of 3 and 256 KiB 2 of 2. At
  1 MiB, the first run stopped after 4,694 bytes (killed at 60 s); the next two gave 0 bytes.
- #916's `--raw` (heads 5f267917 and b8b49b71): 16 and 64 KiB, and 1 MiB one way, passed; 256 KiB
  passed 3 of 4 (the stop: after 2,048 bytes, in a clean run); 1 MiB stopped after 41,914 and 32,196
  bytes (the second after a killed run). Plain and `--raw` at 1 MiB, three each: 0 bytes.
- Runs shared a sandbox until the 256 KiB sitting, whose runs each had a fresh one; a killed attach
  may leave its program running, so a run is clean only if no earlier run in its sandbox was killed.

So attach is a byte pipe one way; both ways at once, in those runs, all passed up to 64 KiB, most
but not all at 256 KiB (only `--raw` stopped), none at 1 MiB; #916's description counts later runs.

## Bounds

- Measured on AVF only; the Linux tiers were not run.
- At filing, before the fix, the cause was not established. The hypothesis (assumed): the relay loop
  awaited the stdin frame's send (`crates/proxenos-test-client/src/main.rs` at 787f82d4, the
  `Step::Stdin` arm's `conn.send(..).await`) inside the loop that also read the guest's output. The
  attach-stall lane's trace placed the `--raw` stall between that loop and the daemon's attach relay
  (rr-stall-scope-1), and ce8cb033 replaced the loop (`crates/proxenos-test-client/src/attach_relay.rs`).
- Assumed, not measured (marked so after the close, in PR #927): a person typing at a terminal does
  not reach these volumes; a program-to-program user of attach does.

## Candidate fix

- Send stdin from its own task (or a bounded channel drained beside the output read), so a blocked
  send never stops the output read.
- First, confirm the hypothesis with a client-side trace of where the loop waits during a stall,
  and check the daemon's per-connection relay for the same shape.

This fix is the next lane after #916 merges.
