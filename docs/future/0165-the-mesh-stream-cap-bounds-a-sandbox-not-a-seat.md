# future/0165 — The `.mesh` stream cap bounds a sandbox, not a seat

> **Status:** Open
> **Kind:** limitation
> **Blocking:** Not blocking; the cap does what gortyn/phase-5 decision 5
> asked. `MESH_STREAM_LIMIT = 4` bounds each sandbox's concurrent `.mesh`
> streams, and gortyn/5.4 measured `remote-gate`'s live peak at 1, so the
> number stands. Four things sit outside it. (a) The cap is per SANDBOX:
> 25 or more declaring sandboxes on one dialing seat can together exhaust
> one target's ~100 concurrent QUIC streams per connection. Six are enough
> when none of them reads: 24 full streams leave too little of that
> connection's 32 MiB (`MESH_CONNECTION_WINDOW`), and all other SSH from the
> seat to that target stands still until enough is read or closed. (b) A dead seat
> holds a slot for the dial's bounded phases: ~60 s at the gortyn/phase-5
> close (two 30 s phases, a third unbounded). Since 2026-10-29 (#779) every
> phase is bounded at `FIRST_FRAME_TIMEOUT` (30 s): a seat that never
> answers the transport dial frees it at ~30 s, but a target that completes
> the handshake and then stalls holds it through the dial, the stream open
> (the bound #779 added) and the decision read, ~90 s at worst — plus up to
> `CACHED_ANSWER_TIMEOUT` (10 s) first when a silent cached connection is
> tried. (c) The dial loop's enqueue has no timeout, so a stalled loop
> holds the caller and its slot; the dial's `open_stream` is bounded since
> 2026-10-29 (#779: `FIRST_FRAME_TIMEOUT` on a registered candidate, and on
> a cached connection the t13/12 silence bound). (d) There
> is no per-target cap below the QUIC stream limit.
> **Trigger:** a dialing seat running 25 or more declaring sandboxes, or six
> or more that do not read, a slot observed held against a stalled target, or
> a change to `mesh_transport_config` (100 streams, 32 MiB) or to the
> iroh/noq transport defaults (~60 s, re-checked at `7d72e465`, after iroh
> 1.2).
> **Related:** `docs/prds/gortyn/phase-5-sandbox-mesh-ssh.md` (P5-7, §Deferred),
> `docs/prds/gortyn/results/M5.4-real-fleet.md` (the cap, measured),
> [future/0122](0122-agent-forwarding-stream-cap-is-per-door-not-per-seat.md).

## What was measured

`remote-gate fast` from an AVF sandbox opened four `.mesh` streams, strictly
one after another: mkdir 0.20 s, rsync 1.68 s (26.8 MB up), the gate
175.4 s, cleanup 0.20 s. The peak is 1, from the audit's
allowed → closed pairs; `results/M5.4.jsonl`. The live cap test held 4,
refused the 5th `mesh_stream_limit`, and admitted a login once the four were
released.

## The fix it wants

- **(a) and (d):** a per-TARGET bound on the dialing seat, below the
  transport's stream limit, and low enough that unread streams leave the
  host's own SSH running: 23 full ones do, 24 do not
  (`MESH_CONNECTION_WINDOW`). This is the same shape `future/0122` asks of
  the agent-forwarding door.
- **(b) and (c):** a timeout on the loop enqueue (the `open_stream` half
  landed in #779), releasing the slot, with a pin that a stalled loop frees
  the slot within the bound.
