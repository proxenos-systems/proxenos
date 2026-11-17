# owed/release-readiness/t9/48 — a request with a capability key the certificate shim refuses is approved, then fails at sign
> **Status:** Owed
> **Kind:** hardening
> **Owed-because:** cost
> **Blocking:** None (operator ruling rr-t948-blocking-1)
> **Filed:** 2026-11-16 — rr-phone-compose-s2 (phone-side compose S2, PR 1, #859's review); number assigned by proxenos-cf

## The gap

LLM Root's request decode checks a present capability key's form, 32 bytes of hex
(`CeremonyRequest.Existing.capabilityPubkey()` and `New.capabilityPubkey()` in
`ios/ProxenosRoot/ProxenosRoot/CeremonyRequest.swift`), and refuses a key equal to its
member's endpoint or repeated across members (`CeremonyRequest.init(from:)`). It does
not run the certificate shim's own checks, and the shim's mint refuses more: a key that
is not a canonical point, or a point of low order. A request carrying such a key
therefore decodes, passes the import checks, shows an enabled sign button and is
approved, and only then fails inside `CeremonyEngine.sign`, at the mint, with the shim's
error. No snapshot is signed and the record does not move, so it fails closed, though the
certificates of the members minted before the refused one (existing members first, then new)
have already been signed and are discarded. But the person approves a request the phone
cannot sign.

`KeylessDigestTests.theReportedKeyPassesTheCrateAndTheFirstOneDoesNot()` shows one such
key: 32 bytes the shim refuses.

The gap predates the keyless change: the mint comment that said the decode had already
validated every key was false before it, and #859 rewords it.
The decode's own comment (`CeremonyRequest.init(from:)`) still says its key rules
pre-validate what mint enforces; it is left as it stands until this item's fix, which
rewords it.

## Candidate fix

Run the shim's own key check at import, in the existing decode validation, so such a
request is refused before it reaches the approval screen. The check lives in a guarded
signing file, so the change is the operator's by name.

## Close

Closes when a request carrying a key the shim refuses is refused at import, pinned by a
test with such a key, and proved through a splice that removes the check, and the decode
comment is reworded.
