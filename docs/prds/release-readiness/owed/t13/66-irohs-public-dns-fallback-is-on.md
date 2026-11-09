# owed/release-readiness/t13/66 — iroh's public DNS resolver fallback is on

> **Status:** Owed
> **Kind:** hardening
> **Owed-because:** cost
> **Blocking:** **Gate BETA, outside distribution**: before the first distribution outside the
> PBC (external TestFlight, outside beta bundles).
> **Filed:** 2026-11-09 — the rr-owed-filing builder, from the operator's decision of 2026-11-08; number assigned by proxenos-cf

## The gap

`proxenos-ipc` builds its iroh endpoint without a DNS resolver of its own
(`build_endpoint`, `crates/proxenos-ipc/src/transport.rs:582-610`). So iroh 1.4.1 builds its
default resolver from the system configuration (`iroh-1.4.1/src/endpoint.rs:264-268`).

That resolver keeps a fallback tier of public resolvers: Cloudflare, Google and Quad9.
- The default fallback mode is `Deferred`: the public resolvers are queried once every system
  nameserver has failed or timed out (`iroh-dns-1.4.1/src/dns.rs:224-251`).
- An empty fallback list means the default public resolvers, not none
  (`iroh-dns-1.4.1/src/dns.rs:534-540`).
- The providers are listed in `n0-dns-resolver-0.1.0/src/public_resolvers.rs:53`.

So when the system nameservers fail, the desktop app and proxd send their lookups to third-party
resolvers.

## Bounds

- The desktop app (`app/src-tauri`, through `proxenos-ipc`) and proxd are affected.
- iOS is not affected: the iOS app links no iroh (beta-2 `ios/mesh-cert-ffi/Cargo.toml` names it
  only in a comment).

## Candidate fix

Pass `Endpoint::builder(..).dns_resolver(..)` a resolver built with system defaults and
`FallbackMode::Never`. The proof is a pcap on desktop and on proxd: with the system nameservers
failing, no query leaves for a public resolver.
