# owed/release-readiness/t13/53 — an egress refusal flood can hold the whole blocking pool

> **Status:** Fixed
> **Kind:** limitation
> **Owed-because:** fix-optimization
> **Filed:** 2026-11-04 — release-readiness refusal legibility (future/0214), local review round 2's pre-check (the review cap); fixed as a doc correction at the cap, the structural bound owed (rule B: no new mechanism inside a fix); number claimed from proxenos-cf
> **Fixed:** PR #1000 (2026-12-21) — shipped crates/proxenos-sandbox/src/egress/notice.rs::refused: the notice lock is taken before a blocking thread is, so one sandbox holds one thread for its notice, and 257 at most with its name lookups; deviation the bound is per sandbox, so 256 container sandboxes that flood at once can still hold the whole pool, and a refusal cancelled while it waits for the lock now writes no notice; pin crates/proxenos-sandbox::refusals_waiting_for_the_writer_hold_no_blocking_thread, run 20261222-054205Z-994340-000000 MET 0/1; applies when a container sandbox's egress is refused

## The gap

`RESOLVE_DEADLINE`'s doc used to promise that the egress path's blocking work "never fill[s] the
runtime's blocking pool (512 threads, shared with the VM backends)": a name lookup (`getaddrinfo`,
uncancellable) holds a clone of its connection's `MAX_INFLIGHT_EGRESS` permit until the OS resolver
gives up, so lookups in flight never exceed 256.

Since future/0214 a container-tier refusal also takes one `spawn_blocking` thread to publish its
notice line (`EgressNotice::refused` → the control-directory write, under the sandbox's notice lock),
while the connection still holds the same permit. A connection whose name stalled past
`RESOLVE_DEADLINE` is refused `dns_resolution_failed` and publishes, while its lookup thread keeps
running. So a flood of CONNECTs to stalling names (a wildcard policy, a silent resolver) can briefly
hold up to 2 × `MAX_INFLIGHT_EGRESS` = **512** blocking threads — the whole pool — where it held at
most **256** before. Other `spawn_blocking` work (the VM backends' helpers on the same host) queues
behind them. Publishes coalesce and are brief, so the window is short; the doc now states the bound.

## Bounds

- No refusal's decision or answer changes; only blocking-pool headroom for the daemon's other
  `spawn_blocking` users during a flood.
- Bounded: never more than 2 × `MAX_INFLIGHT_EGRESS`.

## Candidate fixes

1. One long-lived writer task per sandbox (a channel into it), so publishes take no pool thread.
2. Take the notice lock asynchronously (a tokio `Mutex`, its owned guard moved into the blocking
   write), so a sandbox holds at most one pool thread for its notice at a time.
3. A small semaphore on notice publishes, sized below the pool's headroom.
