# owed/release-readiness/t13/154 — A `CredentialEnv` frame dropped unsent is not zeroized

> **Status:** Owed
> **Kind:** hardening
> **Owed-because:** cost
> **Blocking:** After 1.0 (operator, 2026-12-22).
> **Filed:** 2026-12-10 — the control-channel split lane (fix/control-channel-duplex-stall), from its plan's custody table (owed/release-readiness/t13/151; the operator picked an owed item, under rr-st-plan-1's third condition); number assigned by the orchestrator

## The gap

The control-channel owner zeroizes a `CredentialEnv` frame's values only after the frame's send
succeeds (`send_then_scrub`, `crates/proxenos-sandbox/src/backend/control_channel.rs`). Three exits drop
the frame with its plaintext values still on the heap, until the allocator reuses the memory: a send that
fails (as before t13/151); the writer loop dropped mid-send because the reader loop ended first (the guest
closed, or a receive error), an exit t13/151's split added; and frames still queued in the outgoing FIFO
when the owner ends (as before). Only proxd can reach that memory in each case.

## Bounds

- Inferred from the code, not measured: no test drops a frame on any of the three exits.
- The send's own `Framed` write buffer stays the documented non-zeroizing window (future/0001); this item
  does not change it.

## Candidate fix

- Zeroize a `CredentialEnv` on every exit, for example a drop guard that owns the frame's values from the
  enqueue to the scrub, with a test per exit.
