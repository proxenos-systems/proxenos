# owed/release-readiness/t13/17 — the engine's sealed-session set is never pruned

> **Status:** Owed
> **Kind:** deferred-refinement
> **Owed-because:** fix-optimization
> **Blocking:** None: Nothing. One session id (16 bytes plus table overhead) is kept per closed
> session until the daemon restarts; lookups are unaffected. The session rate is unmeasured
> (rr-owed-bulk-1117-1).
> **Filed:** 2026-10-29 — rr-t13-11 builder (owed/release-readiness/t13/11's fix; arbiter ruling rr-t13-11-1 Q3 (a): never prune in that fix, file the pruning)

## The gap

`owed/release-readiness/t13/11`'s fix makes the capability engine seal a
session in `revoke_session_capabilities` before its snapshot, so every mint
path refuses a grant bound to, or issued by, a closed session
(`crates/proxenos-capabilities/src/engine.rs`, `CapabilityEngineImpl::sealed`).
The set keeps every closed session's id for the life of the daemon process:
one `SessionId` (16 bytes plus hash-table overhead) per session ever closed.

## Bounds

- Growth is one entry per session close; a restart empties it. The daemon
  opens a session per connection (the app holds one and reconnects; each CLI
  invocation opens one). The per-seat session rate is unmeasured.
- Nothing else is affected: lookups are hash lookups under the read side the
  mint already holds.

## Candidate fixes (unverified)

- Prune a sealed id once nothing can still mint for that session: in
  production only an async launch job outlives its session
  (`JobRegistry::drop_session`), so the job registry could tell the engine
  when a closed session's last running job ends. That is one more engine
  method plus a race to pin (the prune against a job still minting).
- Or bound the set by age, if a measured session rate makes the growth matter.
