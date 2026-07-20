# future/0042 — Explicit signature domain separation for mesh-cert message types

> **Status:** Resolved
> **Kind:** hardening
> **Severity:** low
> **Resolved:** byzantion/5.1 (2026-07-09, ADR 0019) — all three root-signed types sign
> under per-type domain labels; rode the v2 format bump exactly as recorded.
> **Blocking:** all three root-signed types sign under per-type domain
> labels; rode the v2 bump exactly as recorded.
> **Note:** The recorded trigger fired exactly as written: the 0043 signed
> relay set forced the v2 format bump and this hardening rode it. All three
> root-signed types now sign `LABEL || payload` under per-type, per-version,
> NUL-terminated labels. (Original Severity:) Low — defense-in-depth /
> future-format robustness; not exploitable in the frozen v1 format.
> **Date:** 2026-07-05 (recorded from the byzantion/2.3 close-adjacent
> adversarial review of the cert handling).
> **Related:** `docs/architecture/mesh-cert-crypto-review.md` (the full review,
> where this is hardening note 1); `crates/proxenos-mesh-cert` (the frozen
> format); invariants.md "the cert format is FROZEN at byzantion/1.2";
> `0043-authorized-relay-set-and-relay-entitlement.md` (candidate co-trigger —
> if the signed relay bucket forces a format bump, this hardening rides the
> SAME bump; a new signed payload type makes domain separation more pressing).

## The observation

The single P-256 root key signs three distinct message types — `CertPayload`,
`SnapshotPayload`, and `RevocationPayload` — with plain ECDSA over the raw
prost payload bytes and **no domain-separation prefix or context string**. The
three wire containers (`DeviceCert`, `SignedSnapshot`, `RevocationList`) are
byte-identical `{payload: bytes#1, sig: bytes#2}` messages, so all type safety
is emergent from the inner-payload schema — nothing in the *signed bytes*
identifies which type they are.

## Why it is not a bug today

Cross-type signature confusion is blocked in the frozen v1 format, but
*incidentally* rather than by design:

- **Field-1 wire-type divergence.** `CertPayload` field 1 is `endpoint_id`
  (length-delimited); `SnapshotPayload` field 1 is `format_version` (varint);
  `RevocationPayload` field 1 is `seq` (varint). prost rejects a wire-type
  mismatch on a known field, so no one type's bytes decode as another's.
- **Mandatory pinned-key-at-a-fixed-tag.** Verification requires the pinned
  key to appear verbatim at a fixed tag (`issuer_key_sec1` at cert tag 13;
  `authority_key_sec1` at snapshot tag 3) — a de-facto separator a cross-typed
  payload structurally lacks.
- **The root never signs attacker-chosen bytes.** `mint` / `sign_snapshot`
  force-stamp the identity fields; the raw signers are `#[cfg(test)]`; and the
  FFI shim exposes only the stamping builders plus pure assemblers.

So there is no reachable attack. But the property rests entirely on the frozen
field layout: a future `format_version` that aligned a field-1 wire type, or
dropped the mandatory issuer/authority pin field, could silently reintroduce
cross-protocol confusion.

## The fix, when triggered

Prefix each signed message with an explicit, per-type domain-separation label
(a short constant byte string naming `cert` / `snapshot` / `revocation` plus
the format version) before signing and before verifying. That makes the
separation guaranteed rather than emergent, and survives any future field
re-layout.

Because the cert and snapshot formats are FROZEN at byzantion/1.2, adding a
signing prefix is itself a `FORMAT_VERSION` / `SNAPSHOT_FORMAT_VERSION` bump:
old verifiers reject-unknown and fail closed, so it is a clean, reversible
change under the existing versioning discipline — never a silent
re-interpretation of already-fielded certs.

## Trigger

There is no standalone trigger — nothing is broken until a future format
change would otherwise reintroduce the confusion surface. Fold the
domain-separation prefix in at the **next `FORMAT_VERSION` /
`SNAPSHOT_FORMAT_VERSION` bump** made for any other reason (a new signature
algorithm, a new `transport_key_kind`, chain intermediates, a PQC hybrid).
