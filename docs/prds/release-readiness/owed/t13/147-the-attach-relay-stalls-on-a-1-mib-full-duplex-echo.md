# owed/release-readiness/t13/147 — The attach relay stalls on a 1 MiB full-duplex echo

> **Status:** Owed
> **Kind:** defect
> **Severity:** moderate
> **Owed-because:** cost
> **Filed:** 2026-12-09 — the test-client-raw lane (feat/test-client-raw, #916), from its live AVF rehearsal (rr-916-answers-1); number assigned by the orchestrator

## The gap

`proxenos-test-client sandbox attach` stops moving bytes when a program in the sandbox echoes its
input back while the client is still sending it, at 1 MiB. It does so on main's client, not only
under #916's `--raw`. Uncited rehearsals on macOS (AVF tier, a throwaway daemon, `head -c N` in the
guest, the input written at once):

- Main's plain `attach` (no flags), on printable input: 16 KiB passed three times. At 1 MiB, the
  first run stopped after 4,694 bytes and was killed at 60 s; the next two gave 0 bytes.
- #916's client (head 5f267917), plain and `--raw`, at 1 MiB: 0 bytes, three runs of each, then.
  Earlier, `--raw` stopped after 41,914 bytes in a new sandbox's first 1 MiB run, and after 32,196
  where an earlier run had been killed; 16, 64 and 256 KiB, and 1 MiB one way, passed.
- A sitting's runs shared one sandbox, and a killed attach may leave its program running in the
  guest, so a run is clean only if no earlier run in its sandbox was killed.

So attach is a byte pipe one way, and both ways only up to the sizes measured.

## Bounds

- Measured on AVF only; the Linux tiers were not run.
- The cause is not established. The hypothesis (assumed): the relay loop awaits the stdin frame's
  send (`crates/proxenos-test-client/src/main.rs`, the `Step::Stdin` arm's `conn.send(..).await`)
  inside the loop that also reads the guest's output (the `tokio::select!` above it). If the guest
  blocks writing output that nobody reads, it stops reading stdin, and that send never completes.
- A person typing at a terminal does not reach these volumes; a program-to-program user of attach
  does.

## Candidate fix

- Send stdin from its own task (or a bounded channel drained beside the output read), so a blocked
  send never stops the output read.
- First, confirm the hypothesis with a client-side trace of where the loop waits during a stall,
  and check the daemon's per-connection relay for the same shape.
