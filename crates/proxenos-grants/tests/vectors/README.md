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
