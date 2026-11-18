# owed/release-readiness/t8/06 — The paid relay's voucher token has no length cap before decode
> **Status:** Owed
> **Kind:** hardening
> **Owed-because:** second-opinion
> **Blocking:** before public launch: No harm is measured. An unauthenticated client can make a
> paid relay base64- and prost-decode a token as long as iroh-relay's HTTP layer admits, a limit
> nothing in the repository measures or pins, while the free path is capped; whether a cap is
> wanted is the operator's call by the item's own text (rr-owed-gates-1117-1).
> **Filed:** 2026-10-30 — T8.4 (B3), the Fable 5.1 format review before the first push

A paid relay reads the Bearer token a seat presents with
`proxenos_mesh_cert::decode_token` (`crates/proxenos-mesh-cert/src/voucher.rs`),
called from agora's hosted gate (`crates/proxenos-agora/src/access.rs`, step 2
of the admission). The token is attacker-supplied, and nothing caps its length
before the base64url and prost decode. The only bound is whatever iroh-relay
and its HTTP layer put on the header or the `?token=` parameter.

T8.4's connect token, the free relay's token, is capped before any decode
(`CONNECT_TOKEN_MAX_LEN`, N8), as ADR 0028 binding rule 2 states for the free
path. Rule 2 says nothing about the paid path. Whether it is meant to leave
that path uncapped is the operator's call at the close triage.

If a cap is wanted, the paid token's maximum is computable the same way N8 was
(the widest voucher a pinned issuer signs is 171 bytes, 228 base64url
characters), and the check belongs before `decode_token`'s base64 step, so
every caller gets it.
