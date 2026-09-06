# future/0104 — SSH certificates (user and host) through the agent broker

> **Status:** Open
> **Kind:** deferred-feature
> **Blocking:** Not blocking. gortyn/3.1's protocol core
> (`crates/proxenos-ssh-agent-broker`) refuses `*-cert-v01@openssh.com`
> blobs TYPED at every place a key blob appears — the `SIGN_REQUEST`'s key,
> the public key inside a userauth to-be-signed blob, the hostbound blob's
> server host key, and the `session-bind@openssh.com` host key — and, in
> the identities answer, WITHHOLDS an upstream certificate blob and counts
> it (`withheld_certificates`) rather than refusing the whole answer, so a
> sandbox is never denied its plain keys because the operator's agent also
> holds a certificate. The reason is fingerprint identity: OpenSSH's
> `ssh-keygen -lf` and `ssh-add -l` print a certificate's fingerprint as
> the fingerprint of the key it CERTIFIES, so hashing the certificate blob
> would produce a string no `ssh-signing` grant carries — a silent
> fail-closed that reads as "the operator never granted this key" when the
> operator did. Refusing typed keeps the audit row honest until the feature
> lands.
> **Trigger:** the first operator whose agent holds a user certificate
> (`ssh-add` of an `id_*-cert.pub` beside its key — Teleport, Smallstep,
> Vault-SSH and the like) or whose fleet sshd presents a host certificate
> (`HostCertificate` in `sshd_config`), or the gortyn/3.4 dogfood hitting a
> `certificate_key` / `hostkey_certificate_unsupported` refusal on a real
> host.

## Shape of the feature

Two halves, both about identity, neither about the wire:

- **User certificates.** Parse the certificate far enough to extract the
  certified public key (the `public key` fields after the nonce, per
  `PROTOCOL.certkeys`), fingerprint THAT, and match the grant on it. The
  `SIGN_REQUEST` is then forwarded with the certificate blob the client
  sent (the upstream agent holds the certificate and signs with the
  certified key's private half). The to-be-signed blob's own public-key
  field carries the certificate too, so the "public key in the blob equals
  the requested key" check stays byte-for-byte. In the identities answer
  the certificate is listed iff its certified key is covered, comment
  rewritten to the certified key's fingerprint like every other entry.
- **Host certificates.** A `session-bind@openssh.com` whose host key is a
  certificate proves the destination by the CERTIFIED key's signature over
  the session id; the destination fingerprint the grant names is the
  certified key's. Whether to also demand a CA the seat trusts is a policy
  question for the grant binding (a `dest_hostkey_ca_fingerprints`
  dimension would be an append-only field), not for the parser.

What stays refused regardless: a certificate as the SIGN_REQUEST's key
whose certified key is NOT in the covered set (same `key_not_covered` row
as a plain key), and any certificate whose principal/validity fields the
broker would have to interpret to decide — the broker fingerprints and
forwards; sshd and the upstream agent validate.
