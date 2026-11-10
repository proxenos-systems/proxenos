# owed/release-readiness/t13/66 — iroh's public DNS resolver fallback is on

> **Status:** Fixed
> **Kind:** hardening
> **Owed-because:** cost
> **Blocking:** **Gate BETA, outside distribution**: before the first distribution outside the
> PBC (external TestFlight, outside beta bundles).
> **Filed:** 2026-11-09 — the rr-owed-filing builder, from the operator's decision of 2026-11-08; number assigned by proxenos-cf
> **Fixed:** f38093b2, #832 (2026-11-09) — the mesh endpoint's resolver is built with the system configuration and iroh's public fallback tier off, for proxd and the agora's coordinator endpoint; the rule is normative (`invariants.md`, `.claude/rules/mesh.md`). Close text, proofs and the odin capture: the release-readiness PRD's T13p block (`results/T13p.jsonl`). True on a seat or relay once it runs a build that holds the change.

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

## Corrections (2026-11-09, at the close)

- **The desktop app is not affected.** "Bounds" and "The gap" say the desktop app sends lookups
  to public resolvers through `proxenos-ipc`. It links no iroh resolver: `cargo tree -p
  proxenos-app --features desktop -i n0-dns-resolver` matches no package, and the same query on
  `proxenos-daemon` shows `n0-dns-resolver` ← `iroh-dns` ← `iroh` ← `proxenos-ipc`. A desktop
  install is affected through its proxd only.
- **The agora is affected too.** Its coordinator endpoint is built by the same constructor
  (`proxenos-agora/src/lib.rs`, through `proxenos_mesh::endpoint::bind_endpoint` and
  `bind_endpoint_view`). Its relay server half builds no resolver.
- **No desktop capture.** The candidate fix asked for a capture "on desktop and on proxd". The
  proof is a capture of proxd and of the resolver on Linux, plus a resolve test run by hand on
  macOS, Linux and Windows (operator rulings rr-rust-privacy-1 and -2).
- **"When the system nameservers fail" is narrower for the daemon than this text implies.**
  Measured on odin: the old proxd sent lookups to public resolvers when the system
  configuration listed NO nameserver. With a nameserver that did not answer, its callers gave up
  each lookup before the public tier was tried (none in a 240-second run); the resolver itself
  reaches that tier on a longer lookup, as the test binary showed.
