# owed/release-readiness/t13/155 — One attach client that stops reading backs up its sandbox's control plane

> **Status:** Owed
> **Kind:** limitation
> **Owed-because:** cost
> **Blocking:** After 1.0 (operator, 2026-12-22).
> **Filed:** 2026-12-10 — the control-channel split lane (fix/control-channel-duplex-stall), from its plan's risks (owed/release-readiness/t13/151; rr-st-plan-1); number assigned by the orchestrator

## The gap

After t13/151's split, one reader loop in the control-channel owner still routes every exec's and
attach's output for a sandbox. An attach client that stays connected but stops reading its own output
(its stdout blocked) fills that attach's event channel; the reader waits on it, the guest's output
backs up behind it, and the guest's control loop, the stream's only reader, then stops taking input, so
the outgoing FIFO fills. Every `exec_in` and `signal` on that sandbox then waits, and a flush waits
until its own deadline. A client that reads again clears it, and so does that client disconnecting:
its relay is then sending to it, and the send fails. Another attach's relay that waits to queue input
on the full FIFO, with no output of its own to send, sees its client go only once the FIFO has room: it
outlives that client, but neither begins the stall nor keeps it. Not t13/151's stall: that one needed
no stalled client.

## Bounds

- Inferred from the code, not measured. Begun by one connected client that stops reading.
- Fixed in #929 (rr-929-t155p1-1): a client that disconnects, or daemon shutdown, with the FIFO full
  no longer keeps it. The relay releases the attach session, and with it the event channel, before it
  queues its hang-up, so the reader's sends to that attach fail at once and the guest's output drains
  (pins `attach_relay_hangs_up_a_full_fifo_when_the_client_goes`, run `20261211-192257Z-44693-000000`,
  and `attach_relay_hangs_up_a_full_fifo_on_shutdown`, run `20261211-192311Z-45637-000000`, each MET 0/1).
- The relay's hang-up, the shutdown one included, still waits for room in the FIFO when the guest
  reads none of it (inferred; whether proxd's shutdown bounds this wait is not traced).
- A relay waiting to queue input on the full FIFO sees its client go late, as the gap says (inferred).
- Since #929, input that meets a dead control channel leaves the relay's input loop waiting, so a
  client that stays connected but stops reading keeps its relay task and socket after the sandbox is
  gone, until it disconnects or proxd shuts down (inferred).

## Candidate fix

- Per-consumer isolation on the reader: route into a consumer without awaiting its room (drop or
  disconnect a consumer that stays full), or give each attach its own data path, so one consumer cannot
  hold the reader.
- For the relay that outlives its sandbox: once input has met a dead control channel, a deadline on
  the downstream loop's send to the client, so a client that does not read cannot keep the relay.
- For an attach whose start waits for room in the full FIFO: `exec_in`'s way, a send that a stop can
  cancel. Today it is judged again only once its request is queued, so after a revoke in that wait the
  program still starts, gets no terminal and is hung up (read from the code).
