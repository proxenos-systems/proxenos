# owed/release-readiness/t9/108 — The single-mesh `run` leaves its relay serving when the coordinator fails to start

> **Status:** Owed
> **Kind:** hardening
> **Owed-because:** later-phase
> **Blocking:** After 1.0.
> **Filed:** 2026-11-29 — join-r2b, from #867's second outside round (the hosted path's fix, 3ca9bcf6), on the operator's ruling rr-867-owed-106-108-1; number assigned by the orchestrator

## The gap

`run`, agora's single-mesh entry point (`crates/proxenos-agora/src/lib.rs`, as on main),
starts the relay half first (`lib.rs:174-186` at e33910e4) and then the coordinator half. The
coordinator's key load and its endpoint bind (`lib.rs:198-215`) return their errors with `?`. On
either error `run` returns while the relay it started is still serving: nothing shuts the relay
server down, and a client the relay admitted is not closed by that error.

The hosted entry point, `run_hosted`, had the same gap; #867's second outside round fixed it there
(3ca9bcf6; `lib.rs:558-561` at e33910e4: the bind's error arm shuts the relay down before it
returns, pinned by `run_hosted_shuts_the_relay_down_when_the_coordinator_bind_fails`). `run` was
left as main has it: the round's finding named the hosted path only.

This item is a reading of the code. Nothing in it was measured.

## What closing it takes

1. `run` shuts its relay down before it returns any error after the relay has started, the key
   load's included.
2. A pin that fails when the shutdown is removed, as `run_hosted`'s does.
