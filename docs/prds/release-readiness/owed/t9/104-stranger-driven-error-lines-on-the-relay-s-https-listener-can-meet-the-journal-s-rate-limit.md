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

#867's second security review found a second source: the QUIC library logs fixed-text ERROR lines for
some datagrams a stranger can send without a handshake, on the coordinator's endpoint, and on the door's
when it is bound to IPv6. Agora's journal layer admits every target's ERROR lines. No address is
printed. Whether such datagrams reach a relay box is unmeasured. This also predates #867.

## Options

Filter the libraries' targets (the relay library's HTTP listener and the QUIC library's socket) below
ERROR in agora's subscriber, or rate-limit them there, or move the errors upstream to a lower level.
