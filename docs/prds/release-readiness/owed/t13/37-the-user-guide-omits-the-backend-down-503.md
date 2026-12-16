# owed/release-readiness/t13/37 — the local-endpoint user guide omits the backend-down 503 and its `Retry-After`

> **Status:** Fixed
> **Kind:** deferred-refinement
> **Owed-because:** later-phase
> **Blocking:** before public launch: A user writing a client from `docs/user/local-endpoint.md`
> learns of one 503 (the offline seat) and not the backend-down 503, its `Retry-After`, or that a
> class alias still answers 404; the guide is what an outside reader gets once the repository is
> public (rr-owed-gates-1117-1).
> **Filed:** 2026-10-30 — rr-endpoint-503 (future/0194), #786's delta review (run 41121580010, the close text's uncovered prose-sweep hit); filed per the operator's ruling of 2026-10-30 (minors as docs only, no code); number reserved by proxenos-cf
> **Fixed:** 31aabce8 (2026-12-15) — `docs/user/local-endpoint.md` gains one paragraph beside the
> offline-seat `503`: a model on a local engine that is known but down, on this seat or a
> reachable one, answers `503` with `Retry-After: 60` and names which, for an exact name, an alias
> to one and `proxenos/default`; a size-floor alias answers `404` while its backend is down, as
> does a model removed, disabled here or never registered. Docs only, as filed; no pin, no run.

## The gap

`docs/user/local-endpoint.md` tells a user what the endpoint answers. It covers one `503`: a
model whose only seat is offline ("Asking for it returns a `503` that names the seat; retry once
it is back"). It does not cover future/0194's answer (#786): a model whose backend is known but
down, here or on a present peer, answers `503` with `Retry-After: 60`, naming where it is served,
so a client that retries 5xx rides out a restart. Nor does it say which requests get it: an
exact model, an alias to one, an `Any` alias such as `proxenos/default`, but not a class alias
(t13/33).

The T13f prose sweep classified this as not stale but uncovered.

## Bounds

- Nothing in the guide is wrong: it under-describes, it does not contradict.
- The changelog fragment (`changelog.d/backend-restart-answers-503.md`) and
  `docs/architecture/endpoint.md` both state the behaviour.

## What closes it

A paragraph beside the offline-seat `503` in `docs/user/local-endpoint.md`: the backend-down
`503`, its `Retry-After`, the request kinds it covers, and that a removed or never-registered
model still answers `404`.
