# future/0199 — a backend's concurrency budget refuses with a 502, its queue depth is never read, and a budget change is remove-then-register

> **Status:** Open
> **Kind:** limitation
> **Blocking:** Not blocking. Three small surprises in the serving seat's budget, measured while
> sizing odin for Hermes: past `concurrency_budget` a mesh request fails at once with a 502 rather
> than waiting; the registered `SerializesWithQueue { depth }` suggests a queue that nothing
> implements; and changing a budget means removing and re-registering the backend, with about 25 s of
> failed routing between.
> **Trigger:** a harness that bursts past the budget in normal use, or the next change to serve-side
> admission.
> **Related:** `docs/prds/gortyn/results/hermes-daily.md` §S1a (D4, the budget change, the ladder);
> `harness-recipes.md` §Hermes "Daily use".

## What was measured

hermes-daily S1a, 2026-10-01, odin-dev serving mac-dev over the mesh (0.27.2):
- At budget 8, C=9 short requests got exactly one 502 per rep: `all candidate backends were
  unreachable: peer refused: saturated` (`hermes-daily-s1-d4-reps.jsonl`). At budget 16, C=20 got 12
  502s on the short shape and 11 on the agent shape (`hermes-daily-s1-ladder-reps.jsonl`).
- The backend was registered `serializes_with_queue: 8`; nothing queued.
- 8 → 16 was `backend remove` then `backend register`, a new backend id; mac-dev routed to it again
  after about 25 s, with two 502s in the window (`hermes-daily-s1-odin-budget-change.txt`).
- One C=20 rep admitted 17 requests at budget 16.

## Why

- The check is `in_flight >= budget → ServeError::Saturated` on the mesh serving path only
  (`crates/proxenos-endpoint/src/serve.rs:349-352`; the local path never runs it). The requester
  records the refusal as a failed dial and, with no other candidate, answers 502
  (`crates/proxenos-endpoint/src/dispatch.rs:275-277`, `:327-330`).
- The check ran before the increment with awaits between, so a burst could race past it, as in the last
  measurement above. Since option 4 a mesh request takes its place in one step and keeps it while a
  cold model loads, so none goes past the budget. The seat's own requests count and are never refused.
- `ConcurrencyProfile::SerializesWithQueue { depth }` is validated, encoded, stored and displayed, and
  read by no routing, admission or serve code (`crates/proxenos-pools/src/types.rs:183-186`).
- Backends have Register, Remove, List and Get, no update (`crates/proxenos-test-client/src/cli.rs:565-619`).

## Options

1. **Make the depth real:** admit up to `budget + depth` with the excess waiting serve-side for a
   bounded time, then refuse. Changes what a saturated seat costs a client from an error to latency.
2. **Refuse honestly:** keep refusing, but as a 503 with `Retry-After` end to end, and say in the
   registration surface that the depth is descriptive.
3. **An update path** for a backend's budget (and other mutable fields) that keeps its id, so a
   resize doesn't drop routing.
4. **Close the race** with a reserve-then-check (an atomic increment that backs out on refusal).
   **Done:** `RouterState::try_enter` looks and counts under one lock.

(4) was a correctness fix on its own; the rest is a design choice.
