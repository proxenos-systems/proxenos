# owed/release-readiness/t9/101 — A root-signed snapshot has byte twins, and the first one installed wins

> **Status:** Owed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** cost
> **Blocking:** None
> **Filed:** 2026-11-28 — join-r2b, from #867's first review round (the security review), on the operator's ruling rr-867-round1-triage-1; number assigned by the orchestrator

*Severity low is the filer's proposal; the severity is the operator's call, pending.*

## The gap

The root signs a snapshot's payload, not the bytes of the message that carries it. So more than one
byte form of one signed snapshot can verify. The install gate compares raw bytes: the door's step 5
answers "already current" only for bytes identical to the installed ones (`door_current` in
`crates/proxenos-agora/src/store.rs`), and the publish path does the same. Whichever form is installed
first is the one a relay holds and serves. An honest member who later offers the other form of the same
snapshot is refused as early, not told "already current", and seats that meet both forms log a refused
rollback with no membership change.

This predates #867: the publish path has compared raw bytes since before the door, and the door follows
it. ADR 0028's rule 6 (the already-current answer needs identical installed bytes) is met as written.

## Options

Compare the verified payload, or a canonical re-encoding, instead of the raw bytes. Or refuse every byte
form but one canonical encoding at ingest.
