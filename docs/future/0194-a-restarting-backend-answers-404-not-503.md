# future/0194 — while a backend restarts, the endpoint answers 404 "not a known model", not 503

> **Status:** Resolved
> **Kind:** defect
> **Severity:** moderate
> **Resolved:** release-readiness/T13f (2026-10-30, #786) — a model whose servable pool is on a
> known-but-down backend answers 503 + `Retry-After: 60`, not 404, on the local seat and across
> the mesh, through an exact id, an alias to one or an `Any` alias; a class alias keeps the 404
> (owed/release-readiness/t13/33); a removed or never-registered model stays 404. Measured
> hermetically (the pins fail on the pre-fix source), not re-run live.
> **Blocking:** **Gate RELEASE** of the release-readiness PRD
> (docs/prds/release-readiness/README.md, hoisted 2026-10-06). Was recorded as
> not blocking a release, but it ends any long agent run that spans a model
> restart on the serving seat: the client sees a permanent-looking 404 for what
> is a transient outage, a harness that retries 5xx (Hermes does) gives up, and
> proxd logs nothing. Measured once, and it cost a 2-hour run.
> **Trigger:** the next change to the endpoint's error mapping or to routing's resolution, or the next
> model update on a seat that serves a long-running harness.
> **Related:** `docs/prds/gortyn/results/hermes-daily.md` §S4 event 5 (where it was measured);
> `harness-recipes.md` §Hermes "Daily use".

## What was observed

hermes-daily S4, 2026-10-04: mac-dev (0.28.2) served Hermes in an AVF sandbox from odin's
`vllm-qwen38fn` over the mesh. The unit restarted at 09:01:08Z and was healthy at 09:05:43Z, 269 s.
For the whole outage, mac-dev's endpoint answered **HTTP 404, "model `qwen3.8-flash-next-vllm` is not a
known alias or model"**. Hermes's outage ladder (15/30/60/60/60 s, honouring a `Retry-After` up to
120 s) covers 5xx, overload and timeouts only, so it made 3 quick attempts and exited, and the stage
failed. Both children and a 2-hour mutation pair were lost. Routing listed the model again within 27 s
of `/health` answering 200. proxd logged no WARN while serving the 404s; its audit log has them, as
`route.decided` rows with outcome `unresolved`, three of them 7 s apart for one child's three
attempts. Excerpts (Hermes's log and request dump, the audit rows): `hermes-daily-s5-evidence.txt`.

## Why

- The serving seat advertises only its routable pools (`crates/proxenos-daemon/src/a2a.rs:314-332`,
  `list_routable_pools`, which keeps only backends whose `reachability = 'reachable'`,
  `crates/proxenos-pools/src/store.rs:106`). When the vLLM probe fails, the pool leaves that list.
- The requesting seat replaces the peer's whole slice on ingest (`crates/proxenos-daemon/src/fleet.rs:156`,
  at `debug`), so the model leaves its routing view too.
- An exact model id that matches no pool resolves `Resolution::NotFound` → `RouteOutcome::Unresolved`
  (`crates/proxenos-routing/src/engine.rs:103`), which the endpoint maps to `not_found`, a 404
  (`crates/proxenos-endpoint/src/dispatch.rs:198-203`).
- The endpoint's one 503 (`no_eligible_error`, `dispatch.rs:531-563`) covers a pool that exists but
  whose **peer** is unreachable, not a peer whose **backend** is down. Nothing in the endpoint sends
  `Retry-After`.

So "this model never existed" and "this model's backend is restarting" are the same answer.

## Options, none chosen

1. **Remember recently-seen models.** A model id that was routable within some window and has
   vanished because its backend went unreachable answers 503 with a `Retry-After`, not 404. Needs a
   bound on "recently" and care that a deliberately removed backend still reads 404.
2. **Keep unreachable pools in the view, filtered later.** Advertise or retain the pool with its
   reachability, and let a filter stage eliminate it, so the existing `no_eligible_error` path (503)
   applies. Wider change: the listing and routing views would carry unreachable pools.
3. **Log it.** Whatever the status, a WARN when an exact id that was routable recently is refused,
   naming the backend's last probe result. Cheap, and useful under either option.

Size: (3) is a patch. (1) and (2) are not: the model is gone from the requester's view because the
serving seat stopped advertising it, so a 503 needs either per-seat memory of what a peer used to
serve or a change to what seats advertise to each other, which is the mesh's model-listing contract.
Either wants a short design before a PR.

Pinning tests: a mesh peer whose backend probe fails mid-run yields 503 + `Retry-After` for the
model it served; a never-registered id still yields 404.
