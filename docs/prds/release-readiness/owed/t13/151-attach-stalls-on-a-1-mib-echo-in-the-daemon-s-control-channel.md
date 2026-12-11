# owed/release-readiness/t13/151 — Attach stalls on a 1 MiB echo in the daemon's control channel

> **Status:** Fixed
> **Kind:** defect
> **Severity:** moderate
> **Owed-because:** cost
> **Filed:** 2026-12-09 — the attach-stall lane (fix/attach-duplex-stall), from its attach trace (rr-stall-scope-1); number assigned by the orchestrator
> **Fixed:** PR #929 (2026-12-11) — shipped crates/proxenos-sandbox/src/backend/control_channel.rs::owner_task; deviation the daemon's attach relay is split too (crates/proxenos-kernel/src/dispatch/sandbox.rs run_attach_relay), the HCS leg is not runnable since the test client's attach is Unix-only, each counted live leg's isolation check lists proxd's inherited working directory, and t13/155's second part (a connected client that stops reading) stays owed; pin crates/proxenos-sandbox/tests/integration/attach_channel.rs::owner_reads_the_guest_while_a_send_to_it_waits; run 20261211-191727Z-32084-000000 MET 0/1; record T13zd; applies when always

## The gap

`proxenos-test-client sandbox attach`, with the client's relay split so it reads while it sends
(owed/release-readiness/t13/147), still stalls when a sandboxed program echoes 1 MiB of input back while
the client is still sending it: plain mode every time measured, `--raw` once in 3 at the final head.
Plain, traced (a throwaway AVF daemon and client, instrumented by an uncommitted patch): the sandbox's
control-channel owner (`owner_task`, `crates/proxenos-sandbox/src/backend/control_channel.rs`) waited
about 60 s, until the kill, in its send of a `PtyInput` frame to the guest, reading none of the guest's
output; the attach relay waited behind it with the input queue full; the client's reader was free. The
guest's half is inferred (no guest instrumentation): its control loop, the stream's only reader, writes
each input to the PTY inline, so it stops reading while the program's unread output is backed up.
Evidence: the lane's trace result (a lane file, not in the repository), sha256
7dcbc23671f68b0e68d4a7a1066e7c3741b0b5ba01fd681f58f3852de2de94c9 (runs T1a, T1b, T5a, T5b). `--raw`'s
stall is inferred, not traced, to be the same: the daemon logged the same WARN after it (Bounds).

## Bounds

- The lane's final live run, 2026-12-09 at head 8fb648eee4299cdbdc74633648782333c94e2bf6 (AVF, a throwaway
  daemon, a fresh sandbox per run, each bounded by a 60 s kill): plain passed 16, 64 and 256 KiB 3 of 3 each and 1 MiB
  0 of 3 (stopped after 28,678, 24,896 and 49,653 bytes); `--raw` passed 16, 64 and 256 KiB 3 of 3 each,
  output equal to input, and 1 MiB 2 of 3 (one stopped after 259,676 bytes). After each of the four stopped
  runs, and no other, the daemon logged `WARN proxenos_sandbox::backend::control_channel: control-channel
  owner: send failed; closing sandbox_id=<id> error=i/o error: Broken pipe (os error 32)`.
- Earlier, in the lane's trace runs, `--raw` with the split client passed 1 MiB 2 of 2 and 4 MiB 2 of 2.
- Measured on AVF only. The owner task serves every VM tier, so the other tiers are assumed to share it.
- Not this item: the client's own write to a full local stdout still holds its input (one thread, the stdout
  write blocks; `crates/proxenos-test-client/src/attach_relay.rs`, the module doc).
- Assumed, not measured: a person typing stays far below these volumes, and a program echoing a large input
  back does not. The old client at 256 KiB (t13/147's gap, the plain and `--raw` bullets): plain 2 of 2, `--raw` 3 of 4.

## Candidate fix

- Split `owner_task`: one writer drains the outgoing frames and the notices, beside a reader that routes
  the guest's frames, so a blocked send to the guest never stops the read. It is shared by every VM tier,
  and `CredentialEnv`'s zeroize after its send has to move with the writer unchanged.
- The daemon's attach relay (`run_attach_relay`) has the same one-loop shape; split it in the same change.
  Its doc (`crates/proxenos-kernel/src/dispatch/sandbox.rs:766`) says that shape is not a candidate for a
  split; this lane's evidence contradicts it, and the doc changes with the split.
- First trace a `--raw` stall, to confirm it waits where plain does.
- This is T1: the operator rules on the scope first, and then on whether Fable reviews it.
