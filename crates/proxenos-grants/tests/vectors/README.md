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

Then confirm no *other* vector moved. Once A3 cuts the grant-record vectors in
`proxenos-mesh-cert`, those pin these same bytes inside signed records and
must be re-checked here too.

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

## Required of the A3 cut

Carry these into the grant golden vectors when A3 freezes them; each closes a
gap the in-code tests cannot:

- **The set vector MUST carry a nonzero `refresh_interval_secs`.** An absent
  cadence is indistinguishable from a dropped one, so a vector without it pins
  nothing about tag 7 — and this is the field that fails OPEN when ignored (a
  pre-field verifier silently falls back to local config alone). The in-code
  literal-byte arms (`the_refresh_cadence_is_pinned_to_field_7_on_the_wire`)
  pin the field number today; the committed bytes are what make a second
  implementation conform.
- **The record vector SHOULD carry `human_in_loop = true`**, for the same
  reason: a false-valued bool is absent on the wire under prost, so a vector
  built from the default pins nothing about tag 10.
- **The record vector MUST carry a present `use_count` (`n ≥ 1`).** The third
  field with that property and the widest-failing of the three: `None` on the
  wire does not mean "no opinion", it means **unbounded uses within the
  window**, so a verifier that drops tag 9 reads every counted grant — the
  inference-egress budget, the count-of-1 admission grant — as a standing one
  and never consults the ledger at all (`verify.rs`'s `None` arm returns
  `Allow` without a `try_spend`; `mint_compare` already calls `(None,
  Some(_))` a `BudgetWiden`). Both in-code fixtures mint `use_count: None`, so
  a vector cut from them would pin nothing here. One record may carry this and
  the `human_in_loop` mark together. In-code pin:
  `the_use_budget_is_pinned_to_field_9_on_the_wire`.
- **The cut MUST carry an unknown-payload-field ACCEPTANCE fixture**: payload
  bytes bearing a deliberately-high unknown tag (the in-code pin uses field
  1000, wire-type 2 — high so legitimate format growth never claims it),
  correctly RE-SIGNED over the new bytes, that every verifier MUST accept
  with semantics equal to the known-field decode. This is the one rule a
  round-trip vector cannot pin: a canonicalizing or strict-refusing second
  implementation passes every mint-produced vector and fails only on bytes
  its own encoder would not emit. In-code pin:
  `a_resigned_unknown_payload_field_verifies_with_known_field_semantics`
  (record and set arms, nested-record drop covered).
- Cut the set vector at the record ceiling only if it stays reviewable —
  boundary behaviour is already covered in-code by
  `the_set_record_ceiling_holds_at_both_edges_at_mint_and_at_verify`.
