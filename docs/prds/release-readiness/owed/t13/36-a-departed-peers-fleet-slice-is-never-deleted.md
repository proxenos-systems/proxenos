# owed/release-readiness/t13/36 — a departed peer's fleet slice is never deleted: its models answer the peer-unreachable 503 until this seat restarts

> **Status:** Owed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** later-phase
> **Blocking:** after 1.0: After a peer leaves the mesh for good, a client asking for a model only
> that peer served gets the peer-unreachable 503 (which invites a retry) instead of a 404, on
> every seat that pulled it, until that seat's proxd restarts (rr-owed-bulk-1117-1).
> **Filed:** 2026-10-30 — rr-endpoint-503 (future/0194), #786's whole-PR review (run 41109012876, finding 1); filed per the arbiter's ruling of 2026-10-30; number reserved by proxenos-cf

## The gap

`FleetView` (`crates/proxenos-pools/src/fleet.rs`) keeps one slice per peer it has pulled, with that
peer's down set. Nothing deletes either. `ingest` replaces a slice only on a successful pull from
the same peer, and `sync_presence` marks an absent peer not-present but never removes its slice
("Slices are NEVER deleted"). Only a restart of this seat's proxd clears them.

So a peer that leaves the mesh for good (removed from membership, retired, moved to another mesh)
keeps answering for its models on every seat that pulled it:

- a model it listed when it left: the engine's peer-unreachable 503 ("served only by mesh peer …,
  unreachable right now; retry once it reconnects"), no `Retry-After`. This predates #786;
- since #786 (future/0194), a model whose backend was down at its last pull: the same 503, from the
  down set. An exact model or an alias to one; an `Any` alias ignores absent peers' down entries.

A client that retries 5xx retries a peer that will not come back, until this seat restarts.

## Bounds

- Every such 503 is truthful about the last thing this seat saw: the model was served there.
- An asleep peer (the case slices are kept for) must keep its slice: it reconnects, and its pools
  route again without a fresh pull.
- The seat already knows membership: the installed mesh snapshot lists the members.

## Remedy

Open for the close triage. Candidate shapes, none chosen:

- delete a slice whose peer is no longer in the installed mesh snapshot;
- an age ceiling on a not-present slice (no measured number exists for one);
- keep the slice but answer 404 for a non-member's models.
