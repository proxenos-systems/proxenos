# owed/release-readiness/t13/46 — an abandoned resolving CONNECT leaves its lookup holding the permit

> **Status:** Owed
> **Kind:** limitation
> **Owed-because:** fix-optimization
> **Blocking:** after 1.0: With a stuck resolver and clients that abandon and reconnect, one name
> can hold several egress permits; at the cap other sandboxes' CONNECTs are dropped at accept
> until the lookups end (within the resolver's budget). Needs both conditions, predates #801, and
> a hostile sandbox gains nothing new (rr-owed-bulk-1117-1).
> **Filed:** 2026-11-03 — #801's `/review high fable` (round 1 finding 1, `proxy.rs` `resolve_and_judge`), filed owed by the operator's ruling rr-main-findings-6 (b); premise corrected by the delta round (run 41785723063, finding 1); number claimed from proxenos-cf

## The gap

While an egress name resolves (row 6f), nothing watches the client: the lookup runs to the OS
resolver's end and holds a `MAX_INFLIGHT_EGRESS` permit throughout. Before #801 the lookup was
awaited inline in the connection's task (`tokio::net::lookup_host`, main `761fb227`
`proxy.rs:552-566`); since #801 (the #786 review's F6, the operator's ruling rr-main-findings-2 (B))
it runs on a detached task sharing the connection's permit. A client that abandons the CONNECT and
connects again starts a NEW lookup while the old one still holds its permit, so one stuck name can
hold several permits at once, about the resolver's budget ÷ the client's retry interval. The client
gives up either on its own connect timeout (ssh `ConnectTimeout`, curl `--connect-timeout`, pip's
15 s default; the common case) or, since #801, on the `502` at `RESOLVE_DEADLINE` (30 s).

So the amplification PREDATES #801, on every host. #801 adds one more trigger (the `502` retry) and
changes nothing else about it.

## Bounds

- Resolver budgets measured on odin (2026-11-03): glibc's `dns` module 20 s (10 s per query name ×
  the search list), systemd-resolved's nss-resolve client 120 s. A client retrying every 5 s holds
  ~4 permits per stuck name on glibc, and ~24 on resolved; one retrying the 30 s `502` holds ~4 on
  resolved.
- The cap still holds by construction: lookups in flight never exceed `MAX_INFLIGHT_EGRESS`, so they
  never fill the runtime's 512-thread blocking pool.
- It needs a stuck resolver or zone for an admitted name AND a client that gives up and reconnects
  while the lookup runs. Which harness clients do, and how fast, is unmeasured.
- What other sandboxes see once the cap is reached: new CONNECTs dropped at accept (no status line,
  the "in-flight cap reached" WARN), recovering as the lingering lookups end (≤ the resolver's
  budget).
- A hostile sandbox gains nothing new: it can already hold every permit with long-lived tunnels
  (future/0083's 2026-09-28 addendum, no per-sandbox share).

## Candidate fixes (unverified)

- **Singleflight per name.** A per-proxy map of in-flight lookups keyed by the HOST alone (the
  answer does not depend on the port; each CONNECT then judges its own port). A CONNECT for a name
  already resolving awaits that lookup (under its own deadline) instead of starting one, so lingering
  lookups are bounded at one per name whatever the clients do. (A `(host, port)` key would leave an
  ssh + https policy two per name; the delta round's finding 5.) Needs insert/remove on
  every exit path, a both-orderings pin, and a splice.
- **Measure first.** Record which harness clients abandon a slow CONNECT, and after how long, before
  building anything.
