# future/0070 — the canonical wire language does not cover the voucher plane

> **Status:** Open
> **Kind:** hardening
> **Blocking:** Not blocking. The hazards are real but unreachable while
> voucher verification has exactly ONE implementation; encoding latitude only
> becomes divergence when a second reader exists. Becomes blocking at the
> FIRST of: a non-Rust relay gate, an independent conformance derivation for
> the voucher family, or a third party issuing or validating vouchers.

At gortyn/1.1 the grant plane gained a canonical wire scan (ADR 0029 decision 1,
amended 2026-08-13): grant record and set payload bytes are walked at verify and
ambiguous encodings refuse, while unknown tags stay accepted. The scan was
deliberately scoped to the grant plane. This records what that leaves open on
the voucher plane, and the trigger for closing it.

## The hazards are identical

`RelayVoucherPayload` is the same shape family as `GrantRecordPayload` — six
singular tags, same crate, same prost 0.13.5 decoder — so it inherits every
behaviour the grant scan was written to refuse:

- **`tier` truncation.** `tier` (tag 3) is `uint32`, and prost's arm is
  `value as u32`. `VOUCHER_TIER_PREMIUM` is 1, and `verify_voucher` compares
  `tier != VOUCHER_TIER_PREMIUM` against the *decoded* value — so a minimal
  five-byte varint of `0x1_0000_0001` truncates to 1 and reads as paid. This is
  the exact analogue of a grant record's `class` selecting the ssh-admission
  label from bits no encoder intended. Since release-readiness T8.4 the BASIC
  tier (2) is admitted too, by `verify_basic_voucher`, so `0x1_0000_0002`
  reads as BASIC there: the same exposure, on the second verifier.
- **Non-minimal varints** in keys, length prefixes, and values.
- **Last-wins duplicate tags**, since `bytes`/`string` merge is `replace_with`.
- **Group wire types**, which `skip_field` implements and proto3 does not have.
- **Container ambiguity reachable from the wire.** `decode_token` →
  `RelayVoucher::decode` takes the whole container from fully attacker-controlled
  bytes — the Bearer token a seat presents to a relay. The grant containers are
  never decoded from attacker bytes this way.

## Why it is not exploitable today

Minting requires the pinned issuer key (`ee/` holds it; `mint_voucher` and
`voucher_signing_bytes` are the only producers, both ours, both prost). Container
ambiguity buys a presenter nothing, because they already choose which token to
present — unlike a grant set, where the set is signed and its record list *is*
the authorization, so a composer could not swap freely.

The operative reason the rule is unenforced is narrower than "not exploitable":
it would buy nothing. There is exactly one implementation of voucher
verification (`proxenos-agora/src/access.rs`), and the Apple rail creates no
second one, because subscribe-bind is fixed-width concatenation carrying no
protobuf types at all. Encoding latitude only becomes divergence when a second
implementation reads it — which is precisely why the grant plane could not wait,
with A3-02's independent derivation scheduled against a format about to freeze.

## What closing it looks like

Apply the eight rules recorded in
`crates/proxenos-mesh-cert/tests/vectors/README.md` → "The canonical wire
language" to `RelayVoucherPayload` and to the `RelayVoucher` container.

Two properties make this cheap later, recorded so they are not re-derived:

1. **It is a pure acceptance narrowing.** Every live voucher was produced by our
   own canonical encoder, so a scan refuses nothing extant, the committed
   fixtures included. Checking this is what corrected ADR 0029's amendment,
   which first said narrowing any frozen format "would invalidate bytes seats
   already hold" — false for all five, since they share one producer and the
   external-signer seams marshal Rust-built signing bytes rather than encoding
   independently. The amendment now carries the accurate rationale.
2. **The sequencing is not symmetric with the grant plane's.** `proxenos-grants`
   had zero production consumers, so its scan could not break anything. The
   voucher is the token every seat presents to a live relay (fsn1 has enforced
   entitlement since 2026-08-06), so a new refusal path is a fleet-access risk.
   Scan the live vouchers to confirm they are canonical, THEN enable — not the
   reverse.

## Precedent

`future/0042` is the same shape and closed the same way: a recorded hardening
with a named trigger, which rode the v2 format bump when `future/0043`'s signed
relay set forced one. Its note records that "the recorded trigger fired exactly
as written". No open item currently plans a voucher `format_version` rev —
`0057`'s deployment rings separate structurally by issuer key rather than by
payload change, and the free-tier machinery preserved in `0046` is descoped —
so this item carries its own trigger rather than riding one.
