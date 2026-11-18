# owed/release-readiness/t9/65 — a relay row missing a key is refused without its position

> **Status:** Owed
> **Kind:** hardening
> **Owed-because:** cost
> **Blocking:** None — the arbiter's default: the request is still refused, and neither composer emits such a row
> **Filed:** 2026-11-17 — rr-relay-inputs, from the second cross-model review of #862 (its finding 7), on the arbiter's ruling rr-862-codex-delta2-triage-1; number assigned by proxenos-cf

Anchors: `release-readiness/beta-2` at `9fafe50d`; `ios/ProxenosRoot/ProxenosRoot/CeremonyRequest.swift`
as of #862's head.

## The gap

The phone's request decode applies the relay set rule (`relay_set_input_errors`, through the
shim) after Swift's own decode of the relay rows. `CeremonyRequest.Relay` is a synthesized
`Codable` struct with non-optional `name` and `url`, and `init(from:)` decodes `[Relay]` first
(`CeremonyRequest.swift`, the `relays` key). A row missing `name` or `url`, or with a field of
the wrong JSON type, throws `DecodingError` there: the request is refused, but with the decoder's
text, not "Relay entry N" and the rule's reason. The behaviour came with #64.

Neither composer (the desktop app, the spike's `mesh-root compose-request`) emits such a row,
so the gap is a hand-written or corrupted request.

## The fix, proposed

Decode each relay row leniently enough to name it, for example as optional fields, and refuse
a missing or wrongly typed field as `badRelayEntry(position, reason)` with a fixed reason that
names the field and repeats nothing from the entry. That edits `CeremonyRequest.swift`, one of
the bounded-egress guard's signing files (new approved-change entries), and adds person-visible
text, so it needs the operator's approval of the behaviour and the sentence.
