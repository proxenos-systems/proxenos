# owed/release-readiness/t13/155 — One attach client that stops reading backs up its sandbox's control plane

> **Status:** Owed
> **Kind:** limitation
> **Owed-because:** cost
> **Filed:** 2026-12-10 — the control-channel split lane (fix/control-channel-duplex-stall), from its plan's risks (owed/release-readiness/t13/151; rr-st-plan-1); number assigned by the orchestrator

## The gap

After t13/151's split, one reader loop in the control-channel owner still routes every exec's and
attach's output for a sandbox. An attach client that stays connected but stops reading its own output
(its stdout blocked) fills that attach's event channel; the reader waits on it, the guest's output
backs up behind it, and the guest's control loop, the stream's only reader, then stops taking input, so
the outgoing FIFO fills. Every `exec_in` and `signal` on that sandbox then waits, and a flush waits
until its own deadline. A client that reads again clears it, and so does one that disconnects.

## Bounds

- Inferred from the code, not measured. Begun by one connected client that stops reading.
- Fixed in #929 (rr-929-t155p1-1): a client that disconnects, or daemon shutdown, with the FIFO full
  no longer keeps it. The relay releases the attach session, and with it the event channel, before it
  queues its hang-up, so the reader's sends to that attach fail at once and the guest's output drains
  (pins `attach_relay_hangs_up_a_full_fifo_when_the_client_goes` and
  `attach_relay_hangs_up_a_full_fifo_on_shutdown`).
- The relay's hang-up still waits for room in the outgoing FIFO: with a guest that reads none of it,
  the hang-up, the shutdown one included, still waits (inferred; whether proxd's shutdown bounds this
  wait is not traced).
- Not t13/151's stall: that one needed no stalled client.

## Candidate fix

- Per-consumer isolation on the reader: route into a consumer without awaiting its room (drop or
  disconnect a consumer that stays full), or give each attach its own data path, so one consumer cannot
  hold the reader.
