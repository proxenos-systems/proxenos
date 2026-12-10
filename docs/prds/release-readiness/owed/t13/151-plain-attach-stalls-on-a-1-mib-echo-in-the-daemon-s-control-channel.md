# owed/release-readiness/t13/151 — Plain attach stalls on a 1 MiB echo in the daemon's control channel

> **Status:** Owed
> **Kind:** defect
> **Severity:** moderate
> **Owed-because:** cost
> **Filed:** 2026-12-09 — the attach-stall lane (fix/attach-duplex-stall), from its attach trace (rr-stall-scope-1); number assigned by the orchestrator

## The gap

`proxenos-test-client sandbox attach` without `--raw` still stalls when a sandboxed program echoes 1 MiB
of input back while the client is still sending it, with the client's relay split so that it reads while
it sends (owed/release-readiness/t13/147; the lane's uncommitted prototype of that fix): 0 of 2 runs passed
on AVF. In the lane's trace (a throwaway AVF daemon and client, instrumented by an uncommitted patch), the
sandbox's control-channel owner (`owner_task`, `crates/proxenos-sandbox/src/backend/control_channel.rs`)
waited about 60 s, until the kill, in its send of a `PtyInput` frame to the guest, reading none of the
guest's output; the attach relay waited behind it with the input queue full; the split client's reader
was free, nothing unread on its socket. The guest's half is inferred, not measured (no guest
instrumentation): its control loop, the stream's only reader, writes each input to the PTY inline, so it
stops reading while the program's unread output is backed up. Evidence: the attach-stall lane's trace
result (a lane file, not in the repository), sha256
7dcbc23671f68b0e68d4a7a1066e7c3741b0b5ba01fd681f58f3852de2de94c9 (runs T1a, T1b, T5a and T5b).

## Bounds

- `--raw` with the split client was not affected in any run up to 4 MiB (1 MiB 2 of 2, 4 MiB 2 of 2,
  each about 1 s). That is a count of four runs, not a bound.
- Measured on AVF only. The owner task serves every VM tier, so the other tiers are assumed to share it.
- Assumed, not measured: a person typing at a terminal stays far below these volumes, and a program
  echoing a large input back does not. Plain mode with the split client was not run below 1 MiB. With
  the old client (t13/147:15-18), plain passed 256 KiB 2 of 2, and `--raw` stopped once in 4 there,
  after 2,048 bytes.

## Candidate fix

- Split `owner_task`: one writer drains the outgoing frames and the notices, beside a reader that routes
  the guest's frames, so a blocked send to the guest never stops the read. It is shared by every VM tier,
  and `CredentialEnv`'s zeroize after its send has to move with the writer unchanged.
- The daemon's attach relay (`run_attach_relay`) has the same one-loop shape; split it in the same change.
- This is T1: the operator rules on the scope first, and then on whether Fable reviews it.
