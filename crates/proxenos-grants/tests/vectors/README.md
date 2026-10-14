# Binding golden vectors (gortyn/1.1)

The canonical encoding of each launch class's binding. These bytes ride inside a
root-signed grant record, so **the signature freezes them** even though
`proxenos-mesh-cert` never interprets a binding — changing a file here changes
what every grant ever signed means.

They are also the cross-language contract. A signing device encodes a binding
from the fields it rendered to a human; a verifier decodes those same bytes. A
one-byte disagreement between the two encoders means the human approved
something the fleet did not enforce.

| File | Contents |
|---|---|
| `binding-ssh-admission.bin` | Two dialer `device_uuid`s (the canonical-UUID fixture values `PEER`/`OTHER` — regenerated at the gortyn/1.1 v3 identity cut, ADR 0030) × the `ssh` service |
| `binding-ssh-signing.bin` | Self-requester, one key fingerprint, userauth only, user `git`, one destination host key |
| `binding-inference-egress.bin` | Three provider scopes — (`anthropic`, any endpoint, `claude-x`), (`openai_compatible`, `api.groq.com`, `gpt-oss`), (`openai_compatible`, any endpoint, `llama`) — × request class `large`; the mixed `any_endpoint_host` bits pin that bit's place in the canonical order |
| `binding-ssh-signing-wildcards.bin` | Self-requester, BOTH kinds, `any_user`, `any_destination`, namespaces `file`/`git` — the only vector in which the SSHSIG vocabulary value and the namespace set appear at all |
| `binding-ssh-signing-unbound.bin` | The requester dimension carried by the SET (`allow_self_requester = false` + two uuids), userauth only, user `git`, one destination host key AND `allow_unbound_destination` — the inverse of the vector above on both destination bits |
| `binding-inference-egress-any.bin` | One endpoint-pinned `anthropic` scope with `any_model`, × `any_request_class` — the class's two remaining wildcard bits |

The last three exist because the first three leave every affirmative wildcard
bit in the signing class, the whole SSHSIG arm, and the requester set at a
default that is **absent on the wire** — the same argument the record plane
makes for `human_in_loop` and `use_count`. Note especially that the two
destination bits are carried with *different* values across the pair:
`any_destination` (tag 7) and `allow_unbound_destination` (tag 9) are bare
bools, so an implementation that transposes their field numbers encodes
identically wherever the two agree, and only a vector where they differ can
catch it. Verified rather than assumed: transposing the two tags leaves
`binding-ssh-admission.bin`, `binding-ssh-signing.bin` and
`binding-inference-egress.bin` byte-identical — all three still pass — and
fails on `binding-ssh-signing-wildcards.bin`.

Each is checked three ways by `golden_vectors_pin_the_binding_encoding`: the
encoder still produces exactly these bytes; the bytes still decode **from the
file** to the same value; and the result is canonical, which is what the verifier
requires of any binding it will honour.

Regenerate only on a deliberate encoding change:

```sh
cargo test -p proxenos-grants -- --ignored regenerate_binding_vectors
```

Then confirm no *other* vector moved. **A3 has cut the grant-record vectors in
`proxenos-mesh-cert` (2026-08-13), and the six live grant stems there embed
these acceptance bytes inside SIGNED records** — regenerating a binding
acceptance vector therefore invalidates those signatures, and the mesh-cert
freeze gate (`grant_golden_vectors_pin_the_a3_encoding` and the independent
`grant_vector_reference` derivation) fails loudly until the live grant stems
are consciously re-cut with `regenerate_grant_vectors`. That failure means
"this change forces an A3 live-stem re-cut", never a mystery.

## Refusal vectors (frozen — never regenerated)

The acceptance vectors above cannot pin the strict decode regime: each is, by
construction, bytes a permissive second implementation also accepts. An
implementation that skips the re-encode comparison or the set-order check
passes every mint-produced artifact and fails only on bytes its own encoder
would never emit. These files are the committed evidence for the refusals —
each a one-mutation derivative of `binding-ssh-admission.bin`, checked by
`binding_refusal_vectors_are_executable`, which re-derives every file from the
committed acceptance bytes (a deliberate regeneration therefore fails loudly
there, forcing a conscious re-cut) and asserts the exact refusal.
`regenerate_binding_vectors` never writes them: `encode_binding` cannot
produce refusable bytes.

| File | Mutation | Refuses | Rule it pins |
|---|---|---|---|
| `binding-ssh-admission-unknown-tag.bin` | + field 1000, wire type 2, 3-byte body — the same tag the record plane's acceptance pin appends | `NonCanonicalBinding` | The re-encode byte-compare. prost drops the unknown tag silently, so the comparison is the only thing refusing |
| `binding-ssh-admission-unsorted-set.bin` | the two dialer entries swapped (`OTHER` before `PEER` — real canonical UUIDs, so the grammar passes) | `NonCanonicalBinding` | The strictly-increasing set order. These bytes re-encode to themselves, so the byte-compare PASSES — an implementation without the order check fully accepts this file |
| `binding-ssh-admission-nonminimal-varint.bin` | the `"ssh"` length `0x03` (offset 0x4D, the file's only `0x03`) re-spelled `0x83 0x00` | `NonCanonicalBinding` | Varint minimality. prost decodes the long spelling to the same value; the minimal re-encoding differs and the byte-compare refuses — the first executable evidence for a rule previously claimed only in prose |

These are the binding plane's dual of the record plane's unknown-payload-field
ACCEPTANCE fixture (required of the A3 cut, below): record payloads tolerate
unknown fields because verifiers check received bytes; bindings refuse them
because the signing device renders every field it signs. Committed artifacts
on both sides make that two-regime asymmetry executable for a second
implementation, not just for this crate's tests.

## Required of the A3 cut (satisfied 2026-08-13; normative for any re-cut)

The canonical file names, exact field values, record order, unknown-field
suffix, refusal artifacts, and provenance requirements live in the
[`proxenos-mesh-cert` A3 grant-vector manifest](../../../proxenos-mesh-cert/tests/vectors/README.md#a3-grant-vector-manifest).
This file owns the binding inputs; that manifest owns the signed artifact cut.
The cut is exactly thirteen stems / 39 files: six live or unknown-field
stems, three evergreen `u32::MAX` version-refusal stems, three frozen
canonical-encoding stems (the 2026-08-13 matrix resolution), and one frozen
decode-granularity stem (the same-day additive completion). It deliberately
freezes no v2 binding bytes. A future per-class profile owns its new binding semantics,
label, vectors, and reader-first rollout; private synthetic v2 profiles used by
in-code ordering and transition rehearsals are not binding contracts.

The cut MUST satisfy all of these non-default coverage requirements:

- **Set scope is mandatory:** `scope_device_uuid` MUST be present and equal the
  canonical manifest's seat UUID. An absent option emits no field and therefore
  pins neither the tag nor scoped-set semantics.
- **Set issue time is mandatory:** `issued_at_unix` MUST be the manifest's
  nonzero value. Zero is protobuf's wire-absent default and pins nothing about
  tag 6 or the issue-time field used by staleness policy.
- **Set cadence is mandatory:** `refresh_interval_secs` MUST be present and
  nonzero. An absent cadence is indistinguishable from a dropped one and pins
  nothing about tag 7; ignoring a declared cadence fails open by falling back
  to local configuration alone. In-code pin:
  `the_refresh_cadence_is_pinned_to_field_7_on_the_wire`.
- **A true human mark is mandatory:** one record MUST carry
  `human_in_loop = true`. False is absent on the prost wire, so an all-false
  family pins nothing about tag 10. This is a MUST, not an optional coverage
  suggestion.
- **A counted grant is mandatory:** one record MUST carry a present
  `use_count` (`n ≥ 1`). `None` means unbounded uses within the window, so a
  verifier that drops tag 9 never consults the ledger. In-code pin:
  `the_use_budget_is_pinned_to_field_9_on_the_wire`.
- **Re-signed unknown-field acceptance is mandatory at both levels:** the
  record payload and the outer set payload MUST carry the canonical manifest's
  exact field-1000 suffix and remain accepted with equal known-field semantics.
  This is the rule a round-trip vector cannot pin. In-code pin:
  `a_resigned_unknown_payload_field_verifies_with_known_field_semantics`.

The manifest assigns these marks across distinct launch-class records and
defines the set's exact record order; do not substitute the crate's default
fixtures or consolidate the requirements onto different records.

- Do not cut the set vector at the record ceiling: the canonical manifest
  requires exactly three records in a fixed order. Boundary behaviour remains
  covered in-code by
  `the_set_record_ceiling_holds_at_both_edges_at_mint_and_at_verify`.

## The approval request vector (gortyn/phase-6, P6-2)

`approval-cryptokit-v1.json` is the `approval_table` fixture's `ssh-sign`
request. It was built INDEPENDENTLY in Swift from the layout
`proxenos_grants::approval::ApprovalRequest::ssh_sign` documents, then signed
by CryptoKit's `P256.Signing` with a fixed software key. That is the API the
helper's Secure Enclave key shares (`rawRepresentation`, SHA-256 prehash).
`a_cryptokit_signature_over_the_swift_built_request_verifies` requires the
Rust builder to produce the same bytes, and requires `p256` to accept the
signature. The generator is `approval-cryptokit-v1.swift`. CryptoKit's ECDSA
is randomized, so regenerating it changes `signature_hex`, but never
`request_hex` or `public_key_hex`.

`approval-yubikey-piv-v1.json` (gortyn/7.1) is gortyn/7.0's G1 run: a real
YubiKey 5 NFC (fw 5.8.0) slot-9c key, generated on the token with PIN and
touch ALWAYS, signed SHA-256 of an `ssh-sign` request through PIV GENERAL
AUTHENTICATE with the operator's touch (harness head `a1c449a3`; the inputs
and outputs are copied from `docs/prds/gortyn/results/transcripts/M7.0-g1-vector.txt`).
`a_yubikey_piv_signature_over_the_request_verifies_in_both_s_forms` rebuilds
the request from the recorded inputs, converts the token's DER to raw r‖s,
and requires `verify` to accept it AND its high-S twin (G8's measured
behaviour; both arms pinned). It cannot be regenerated without the token;
it is never edited.
