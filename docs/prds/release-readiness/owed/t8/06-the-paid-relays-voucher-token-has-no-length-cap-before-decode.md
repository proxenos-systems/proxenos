# owed/release-readiness/t8/06 — The paid relay's voucher token has no length cap before decode
> **Status:** Fixed
> **Kind:** hardening
> **Owed-because:** second-opinion
> **Blocking:** before public launch: No harm is measured. An unauthenticated client can make a
> paid relay base64- and prost-decode a token as long as iroh-relay's HTTP layer admits, a limit
> nothing in the repository measures or pins, while the free path is capped; whether a cap is
> wanted is the operator's call by the item's own text (rr-owed-gates-1117-1).
> **Filed:** 2026-10-30 — T8.4 (B3), the Fable 5.1 format review before the first push
> **Fixed:** PR #948 (2026-12-16) — shipped: `VOUCHER_TOKEN_MAX_LEN`, 4096 characters, checked first
> in `decode_token` (`crates/proxenos-mesh-cert/src/voucher.rs`), a token over it refused as
> `Malformed` (db85d57e, rr-voucher-cap-1), and ADR 0028 binding rule 2's bullet naming it
> (5148e19b); deviation: none; pins, record T9e, at 5e9ed2a5: splice V-S1 (`15759b5c2ac67f84`), no
> length check: `20261216-191056Z-47330-000000` MET, 4 run / 2 failed
> (`a_voucher_token_at_the_cap_decodes_and_one_past_it_is_refused`,
> `a_voucher_token_decodes_iff_it_is_within_the_cap`); V-S2 (`0d3cbd4ef04c64f7`), a cap under the
> widest voucher: `20261216-191148Z-67535-000000` MET, 4 run / 2 failed
> (`voucher_token_cap_derivation` and the at-the-cap table); V-S9 (`3b00695f962d39c0`), the
> proptest's helper unfixed (532850d2): `20261216-191220Z-79176-000000` MET, 4 run / 1 failed (the
> iff proptest); control `20261216-191254Z-95116-000000` VIOLATED, 13 run / 13 passed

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
