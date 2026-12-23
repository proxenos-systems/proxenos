# owed/release-readiness/t13/29 — LM Studio and oMLX take an empty catalog as a reachable probe with no pools

> **Status:** Fixed
> **Kind:** defect
> **Severity:** moderate
> **Owed-because:** cost
> **Blocking:** Gate RELEASE (track T13's gate, the future/0194 batch; REL-9): If LM Studio or
> oMLX answers a 200 with an empty list while it restarts (unmeasured), its pools are deleted and
> a retrying client gets the 404 that future/0194 was a release item to remove; and invariants.md,
> CLAUDE.md and the closed v1.0/phase-9 PRD each claim a guard the code does not have
> (rr-owed-gates-1117-1).
> **Filed:** 2026-10-29 — rr-endpoint-503 (future/0194). The plan's adversarial reader found it; the PR's first local review round dropped its fix (arbiter ruling, provisional while the operator was away); number reserved by proxenos-cf
> **Fixed:** PR #1024 (2026-12-22) — shipped: both adapters refuse an empty model list as a failed
> check, read before the generative filter (`probe` in `crates/proxenos-backends/src/lmstudio.rs`,
> `fetch_models_status` in `mlx.rs`, afa4881b), so the pools stay and a request for one of those
> models by name gets the 503 with `Retry-After`; `invariants.md` names both adapters, CLAUDE.md's
> headline is true as it stands, and the closed v1.0/phase-9 PRD has a dated note; deviation: a
> user who deletes every model, or runs an engine with none yet, reads the engine as unreachable
> until it has a model or is removed, a cost the operator accepted (rr-empty-model-list-1);
> whether either engine answers empty while it restarts was not measured, and the operator dropped
> that measurement; the tests use a mock server; pins, one cited batch at 51cacc10 on macOS with
> its predictions frozen first, each a `discriminate-package` run read MET with 1 run, 1 failed:
> LM Studio's check removed (`33c5a721a10e94c0`),
> `lmstudio_wiremock_e2e::an_empty_model_list_marks_unreachable_and_keeps_pools`:
> `20261223-033739Z-97529-000000`; oMLX's removed (`92e9d290d2e9a167`),
> `wiremock_e2e::an_empty_model_list_marks_unreachable_and_keeps_pools`:
> `20261223-033745Z-1867-000000`; LM Studio's check moved behind the filter (`2dd470d97b6afa49`),
> `lmstudio_wiremock_e2e::a_list_of_only_embedding_models_is_reachable_and_removes_pools`:
> `20261223-033749Z-3661-000000`; oMLX's moved behind it (`057226eac31bb4bc`),
> `wiremock_e2e::a_list_of_only_embedding_models_is_reachable_and_removes_pools`:
> `20261223-033754Z-5642-000000`; control VIOLATED, all 4 passed: `20261223-033821Z-17827-000000`

## The gap

Both adapters parse their model list with `#[serde(default)]`:
- `ModelsResponse.models` in `crates/proxenos-backends/src/lmstudio.rs`;
- `ModelsStatus.models` in `crates/proxenos-backends/src/mlx.rs`, read after `/health`
  passes.

So ANY 200 JSON body (`{}`, or `{"models":[]}`) parses to a reachable probe with zero pools.
`reconcile_one_backend`'s reachable path then removes every pool the probe did not name, which
here is all of them. invariants.md's destructive-empty rule (§Sandboxing, the bullet "The
destructive-empty rule binds the HOSTED adapters too, and a PARTIAL catalog is the same fault")
says the guard lives in the adapter. vLLM and llama.cpp `Err` on an empty list; these two do not.

Two texts scope the `Err` to a failed answer and then state the rule's purpose as "never
reachable-with-no-pools", which a 200 body that parses as empty contradicts:
- invariants.md's LM Studio adapter bullet (same section): "a non-success status or unparseable
  body → `Err` (the destructive-empty rule — never reachable-with-no-pools)";
- the closed v1.0/phase-9 PRD's probe decision ("The probe's empty result is destructive",
  `docs/prds/v1.0/phase-9-lmstudio-backend.md`, closed in 0.9.0): "an unreadable/failed
  `/api/v1/models` is `Err`, never reachable-with-no-pools".

CLAUDE.md's headline "Destructive-empty binds EVERY adapter" is the third. All three claim
more than the code delivers: the inputs each names do `Err`, but the rule's purpose, as stated,
does not hold for the 200-empty body.

Why it matters for future/0194: the fix there answers 503 + `Retry-After` while a backend's
rows survive a down probe. If either engine answers 200-empty while it restarts or warms up, the
rows are deleted. The local check then finds nothing and answers 404 for the rest of that
outage, and the next pull drops a peer requester's down entry too. **Whether either engine
really answers empty during a restart is UNMEASURED**; the gap is read from the code.

## Bounds

- It predates future/0194's fix: until PR #1024 a 200-empty answer always removed the pools, and
  the next healthy probe upserted them again.
- Before the fix, a user who really deleted every model got the right answer: pools removed, 404.
  Since PR #1024 (2026-12-22) the pools stay, and a request for one of them by name gets the 503
  until a model is added or the engine is removed (rr-empty-model-list-1).

## Candidate fixes (unverified)

- Both adapters `Err` on an empty RAW list, as vLLM and llama.cpp do. This was C4 of
  rr-endpoint-503, dropped from its PR, with a 4-row table pin; the patch is kept in that
  session's report. Its cost: combined with future/0194's 503, "the user deleted every model"
  answers 503 "restarting; retry shortly" until the backend is removed. That is a loosening,
  the operator's call (option (a) in ruling rr-endpoint-503-4).
- Or make the reconcile tell a clean down from a FAULT, and let the endpoint's backend-down
  check skip a faulted backend. That is a registry and schema change.
- Whichever lands, correct all three texts to the code: invariants.md and CLAUDE.md in place,
  the closed v1.0/phase-9 PRD by a dated note, never a rewrite.
