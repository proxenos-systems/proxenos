# owed/release-readiness/t9/152 — A stranger can fill the relay's journal through its plain-HTTP listener

> **Status:** Owed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** cost
> **Blocking:** After 1.0 (operator, 2026-12-21).
> **Filed:** 2026-12-21 — the relay-server lane (owed wave 1), found while planning t9/104

## The gap

Read in `iroh-relay` 1.7.0, the locked version; not run. With TLS on, the relay's plain-HTTP listener logs `Failed to serve connection` at ERROR for a connection that ends in an error (`src/server.rs`, line 1249). Anyone who can reach that port can cause such lines. Enough of them could meet the system journal's rate limit for the service and drop agora's own lines with them, as `owed/release-readiness/t9/104` says of the HTTPS listener.

t9/104's filter cannot cover it. The line's target is `iroh_relay::server`, the target the certificate-renewal errors also use, and neither carries a field, so only the message text tells them apart. The agora README tells operators to look for the renewal errors there.

The line prints the error, not the peer's address.

*Severity low is the filer's proposal, the same as t9/104's.*

## Candidate fix

The stranger-driven line leaves the journal, or is bounded there, while the certificate-renewal errors
stay, with a pin on each.

Candidates, none chosen: ask upstream for a lower level or a target of its own for this line; or bound that
target's lines in agora's subscriber, which could also hold back a renewal error.

Related:

- `owed/release-readiness/t9/104` (the HTTPS listener and the QUIC socket).
- `future/0188` (what the journal may print).
