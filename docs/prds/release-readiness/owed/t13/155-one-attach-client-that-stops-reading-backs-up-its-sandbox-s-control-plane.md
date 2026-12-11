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
Every `exec_in`, `signal` and flush on that sandbox then waits until the client reads again or goes.

## Bounds

- Inferred from the code, not measured. Bounded by that one client: it clears when the client reads or
  disconnects.
- Not t13/151's stall: that one needed no stalled client.

## Candidate fix

- Per-consumer isolation on the reader: route into a consumer without awaiting its room (drop or
  disconnect a consumer that stays full), or give each attach its own data path, so one consumer cannot
  hold the reader.
