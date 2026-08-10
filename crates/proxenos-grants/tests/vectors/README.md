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
