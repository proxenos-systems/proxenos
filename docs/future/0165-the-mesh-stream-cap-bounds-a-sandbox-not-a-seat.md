# future/0165 — The `.mesh` stream cap bounds a sandbox, not a seat

> **Status:** Open
> **Kind:** limitation
> **Blocking:** Not blocking; the cap does what gortyn/phase-5 decision 5
> asked. `MESH_STREAM_LIMIT = 4` bounds each sandbox's concurrent `.mesh`
> streams, and gortyn/5.4 measured `remote-gate`'s live peak at 1, so the
> number stands. Closed on 2026-12-24: (a) the cap was per SANDBOX only, and
> (d) there was none per target. All sandboxes of a seat together now hold at
> most `MESH_TARGET_STREAM_LIMIT = 16` streams to one target, and one that is
> cut short is reset. Three things are left. (b) A dead seat
> holds a slot for the dial's bounded phases: ~60 s at the gortyn/phase-5
> close (two 30 s phases, a third unbounded). Since 2026-10-29 (#779) every
> phase is bounded at `FIRST_FRAME_TIMEOUT` (30 s): a seat that never
> answers the transport dial frees it at ~30 s, but a target that completes
> the handshake and then stalls holds it through the dial, the stream open
> (the bound #779 added) and the decision read, ~90 s at worst — plus up to
> `CACHED_ANSWER_TIMEOUT` (10 s) first when a silent cached connection is
> tried. Longer if another dial to the same seat wins the race and its
> connection then stalls: 30 s more each time. (c) The dial loop's enqueue
> has no timeout, so a stalled loop holds the caller and its slot; the dial's
> `open_stream` is bounded since 2026-10-29 (#779: `FIRST_FRAME_TIMEOUT` on a
> registered candidate, and on a cached connection the t13/12 silence bound).
> (e) The host's own streams have no such bound. They share one connection for
> each target, and 24 full streams that nobody reads, such as suspended `ssh`
> clients, hold up all others on it until enough is read or closed: a new
> `ssh` too, which ends after 30 s with "ssh decision timed out". Two
> leftovers of a sandbox's stream count towards these too, although its slot is
> free: one whose two directions both ended while the target still had bytes of
> it to read, and, at a target whose proxd is older than this change, one that
> was cut after its own direction had ended.
> **Trigger:** a slot observed held against a stalled target, ssh sessions to
> one seat that all stand still, or a change to `mesh_transport_config` (100
> streams, 32 MiB) or to the iroh/noq transport defaults (~60 s, re-checked at
> `7d72e465`, after iroh 1.2).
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

- **(e):** a larger window for the SSH connections that this seat dials, so that
  as many full streams fit as the peer may hold open (`MESH_CONNECTION_WINDOW`,
  `MESH_CONNECTION_STREAMS`). It covers what a target sends to clients that do
  not read, such as suspended ones; not what this seat sends to a target that
  does not read, which fills the target's window.
- **(b) and (c):** a timeout on the loop enqueue (the `open_stream` half
  landed in #779), releasing the slot, with a pin that a stalled loop frees
  the slot within the bound.
