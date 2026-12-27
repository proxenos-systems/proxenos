# owed/release-readiness/t13/178 — the SSH agent's refusal notice can hold blocking threads while it waits, and can outlive its sandbox

> **Status:** Owed
> **Kind:** limitation
> **Owed-because:** later-phase
> **Blocking:** None (operator, 2026-12-21): Nothing a user sees: no refusal's
> answer changes; one sandbox can hold at most 32 of the runtime's 512 blocking threads for a short
> time, and a torn-down sandbox's folder, holding only notice text, can stay until the next daemon
> start removes it.
> **Filed:** 2026-12-21 — release-readiness owed wave, lane linux-sandbox, found while fixing t13/53 and t13/54 for the egress notice; by reading the code, not by a run

## The gap

On the container tier a refused SSH-agent request publishes one line (since `future/0214` the whole file, at most `AGENT_NOTICE_MAX_BYTES`) to the sandbox's control directory (`<state_dir>/sandbox-sockets/<id>/agent-refusal`), through `RefusalNotice::publish_with` (`crates/proxenos-sandbox/src/agent.rs`). It has the two gaps that t13/53 and t13/54 named for the egress notice, which is a separate type and is fixed:

1. `publish_with` takes a `spawn_blocking` thread first and waits for the notice's lock on it. Requests refused at the same time each hold a thread while one of them writes.
2. Nothing closes the notice at teardown. `HostState::teardown` aborts the sandbox's agent task and removes the control directory, but a blocking write already started cannot be aborted. If its staging file or its rename lands while the directory is being removed, the removal fails, the error is ignored, and the directory stays.

## Bounds

- No refusal's decision or answer changes, and nothing is written outside the sandbox's own
  directory.
- Threads: a sandbox's door drives at most `AGENT_DRIVEN_LIMIT` = 32 connections at once, so one
  sandbox holds at most 32 threads this way, against 256 for the egress notice before its fix.
- The leftover directory holds only notice text, no guest reads it, and the next start's
  `reconcile_at_startup` removes it.
- The VM tiers publish into a slot and have neither gap.
- Not measured: both follow from reading the code.

## Candidate fix

The egress notice's own: an async lock taken before the blocking thread and moved into it, and a
`closed` flag that teardown sets before it takes that lock. Teardown has no handle on this notice
today (the daemon's door holds it), so `ActiveSandbox` would keep a clone.
