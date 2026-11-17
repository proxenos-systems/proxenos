# owed/release-readiness/t13/29 — LM Studio and oMLX take an empty catalog as a reachable probe with no pools

> **Status:** Owed
> **Kind:** defect
> **Severity:** moderate
> **Owed-because:** cost
> **Blocking:** Gate RELEASE (track T13's gate, the future/0194 batch; REL-9): If LM Studio or
> oMLX answers a 200 with an empty list while it restarts (unmeasured), its pools are deleted and
> a retrying client gets the 404 that future/0194 was a release item to remove; and invariants.md,
> CLAUDE.md and the closed v1.0/phase-9 PRD each claim a guard the code does not have
> (rr-owed-gates-1117-1).
> **Filed:** 2026-10-29 — rr-endpoint-503 (future/0194). The plan's adversarial reader found it; the PR's first local review round dropped its fix (arbiter ruling, provisional while the operator was away); number reserved by proxenos-cf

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

- It predates future/0194's fix: a 200-empty answer has always removed the pools, and the next
  healthy probe upserts them again.
- A user who really deletes every model gets the right answer today: pools removed, 404.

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
