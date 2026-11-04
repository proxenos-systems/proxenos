# owed/release-readiness/t13/46 — a retried resolve-deadline 502 starts a new lookup while the old one lingers

> **Status:** Owed
> **Kind:** limitation
> **Owed-because:** fix-optimization
> **Filed:** 2026-11-03 — #801's `/review high fable` (finding 1, `proxy.rs` `resolve_and_judge`), filed owed by the operator's ruling rr-main-findings-6 (b); number claimed from proxenos-cf

## The gap

#801 (the #786 review's F6) gave an egress name's resolution `RESOLVE_DEADLINE` (30 s). Past it the
request is refused `dns_resolution_failed` (`502`), and the lookup, which `getaddrinfo` cannot cancel,
keeps a share of the connection's `MAX_INFLIGHT_EGRESS` permit until the OS resolver gives up (the
operator's ruling rr-main-findings-2 (B); `crates/proxenos-sandbox/src/egress/proxy.rs`
`resolve_and_judge`). A client that retries the `502` opens a NEW connection, which starts a NEW
lookup while the earlier one still lingers. On a resolver whose budget exceeds the deadline, one stuck
name can therefore hold several permits at once: about budget ÷ deadline. On main before #801, a
retrying client held one permit per stuck name, because the connection waited out the resolver.

## Bounds

- Measured budgets (odin, 2026-11-03): systemd-resolved's nss-resolve client gives up after 120 s,
  so ~4 permits per stuck name, and the 256-permit cap is reached with ~64 stuck names instead of
  256. glibc's `dns` module gives up after 20 s (10 s per query name × the search list), below the
  deadline, so on a glibc-only host nothing lingers and nothing is amplified.
- The cap still holds by construction: lookups in flight never exceed `MAX_INFLIGHT_EGRESS`, so the
  runtime's 512-thread blocking pool is never filled by them.
- It needs a broken resolver or zone for several admitted names AND clients that retry a CONNECT
  `502` promptly. Which clients do is unmeasured (T13g's own residual). git and curl do not retry by
  default.
- What other sandboxes see once the cap is reached: new CONNECTs dropped at accept (no status line,
  the "in-flight cap reached" WARN), recovering as the lingering lookups end (≤ the resolver's
  budget).
- A hostile sandbox gains nothing new: it can already hold every permit with long-lived tunnels
  (future/0083's 2026-09-28 addendum, no per-sandbox share).

## Candidate fixes (unverified)

- **Singleflight per name.** A per-proxy map of in-flight lookups keyed by `(host, port)`. A CONNECT
  for a name already resolving awaits that lookup (under its own deadline) instead of starting one,
  so lingering lookups are bounded at one per name. Needs insert/remove on every exit path, a
  both-orderings pin, and a splice.
- **Measure first.** Record which harness clients retry a CONNECT `502`, and how fast, before
  building anything.
