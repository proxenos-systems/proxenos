# owed/release-readiness/t9/104 — Stranger-driven error lines on the relay's HTTPS listener can meet the journal's rate limit

> **Status:** Owed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** cost
> **Blocking:** None
> **Filed:** 2026-11-28 — join-r2b, from #867's first review round (the security review), on the operator's ruling rr-867-round1-triage-1; number assigned by the orchestrator

*Severity low is the filer's proposal; the severity is the operator's call, pending.*

## The gap

The relay library's HTTP(S) listener logs every connection error at ERROR (`failed to handle
connection`, in `iroh-relay` 1.5.0's `src/server/http_server.rs`), apart from a peer that only
disconnected. Anyone who can reach the listener can produce such lines. Enough of them could meet the
system journal's rate limit for the service and drop agora's own lines with them.

This predates #867.

## Options

Filter the library's target below ERROR in agora's subscriber, or rate-limit it there, or move the error
upstream to a lower level.
