# owed/release-readiness/t9/106 — The relay's opt-in event sink writes on the runtime's workers

> **Status:** Owed
> **Kind:** hardening
> **Owed-because:** later-phase
> **Blocking:** After 1.0.
> **Filed:** 2026-11-29 — join-r2b, from #867's second outside round, on the operator's rulings rr-867-outside2-1 and rr-867-owed-106-108-1; number assigned by the orchestrator

## The gap

The relay's opt-in JSONL event sink (`EventLog`, `crates/proxenos-agora/src/events.rs:125-129` at
e33910e4) opens its file and appends each line with blocking `std::fs` calls, on the runtime worker
that emits the event. A sink that stalls (a slow or blocked disk, say) holds that worker for as long
as the write takes.

The snapshot door emits one event per decision, so a stalled sink holds a door handler and its
permit: a refusal's after its close, and a successful answer's before the answer is sent. The
door's module doc says so (`crates/proxenos-agora/src/door.rs:53-56` at e33910e4). The relay's
access gate (`access.rs`) and the install gate (`slots.rs`) write to the same sink the same way.

#867's second outside round found the answer case. A fix at the door's one site was drafted and
withdrawn: its pin, an answer that does not wait on a stalled sink, still failed with it, and an
off-worker write would answer the limit for every event, not one. The operator chose a stated limit
in the door's doc and this item.

This item is a reading of the code. Nothing in it was measured.

## What closing it takes

1. The sink's writes run off the runtime's workers (a blocking task or a writer task the emitters
   hand lines to), for every event, with what happens to lines when the writer falls behind stated.
2. A pin per path that waits on the sink today: a door answer and a door refusal each complete, and
   free the permit, while the sink is stalled.
3. The door's module doc drops its stated limit.
