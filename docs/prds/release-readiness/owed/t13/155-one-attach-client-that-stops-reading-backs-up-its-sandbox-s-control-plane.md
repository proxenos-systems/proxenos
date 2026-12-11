# owed/release-readiness/t13/155 — One attach client that stops reading backs up its sandbox's control plane

> **Status:** Owed
> **Kind:** limitation
> **Owed-because:** cost
> **Filed:** 2026-12-10 — the control-channel split lane (fix/control-channel-duplex-stall), from its plan's risks (owed/release-readiness/t13/151; rr-st-plan-1); number assigned by the orchestrator

## The gap

After t13/151's split, one reader loop in the control-channel owner still routes every exec's and
attach's output for a sandbox. An attach client that stops reading its own output (its stdout blocked)
fills that attach's event channel; the reader waits on it, the guest's output backs up behind it, and
the guest's control loop, the stream's only reader, then stops taking input, so the outgoing FIFO fills.
Every `exec_in` and `signal` on that sandbox then waits, and a flush waits until its own deadline.
A client that reads again clears it. A client that disconnects clears it only while the FIFO has room
for the hang-up frame: with the FIFO full, the relay's hang-up waits on it while the relay still holds
the attach's event channel, so the reader stays parked and the stall lasts until the sandbox is torn
down. The relay's daemon-shutdown hang-up waits the same way (inferred; whether proxd's shutdown bounds
this wait is not traced).

## Bounds

- Inferred from the code, not measured. Begun by one client; a disconnect does not always end it
  (above).
- The one-loop relay before the split had the same hang-up shape.
- Not t13/151's stall: that one needed no stalled client.

## Candidate fix

- Per-consumer isolation on the reader: route into a consumer without awaiting its room (drop or
  disconnect a consumer that stays full), or give each attach its own data path, so one consumer cannot
  hold the reader.
- Release the attach's event channel before the relay's hang-up (drop the session's receiver, or send
  the hang-up without waiting on the FIFO), so a client that leaves always frees the reader.
