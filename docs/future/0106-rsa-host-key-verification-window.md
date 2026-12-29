# future/0106 — RSA host-key signature verification is confined to 2048–4096-bit moduli

> **Status:** Resolved
> **Resolved:** release-readiness (2026-12-28) — the wrong reason is fixed, with `ssh-key` 0.7.1
> (`future/0244`): a signature by an RSA host key outside 2048 to 4096 bits is now
> `bind_signature_unsupported` ("cannot check"). The range itself stays, by decision: `ssh-key` 0.7
> would verify 1024 to 8192 bits, and `HostKey::verify` refuses what lies outside before it calls
> the crate. The broker's README states it. Pinned by `hostkey_rsa_size_table.rs`: both of its
> tests fail without the check. What opens this again: a real server with an RSA host key over
> 4096 bits. The text below is as it was filed.
> **Kind:** limitation
> **Blocking:** Not blocking. Measured 2026-09-05 (gortyn/3.1, a scratch
> program over `HostKey::parse` + `HostKey::verify` with throwaway
> `ssh-keygen -t rsa -b N` keys and `openssl dgst -sha512 -sign`
> signatures): `HostKey::parse` admits an `ssh-rsa` blob of ANY canonical
> modulus size (1024, 2048, 3072, 4096 and 8192 bits all parse to `Rsa`
> and fingerprint correctly), but `HostKey::verify` verifies a real
> `rsa-sha2-512` signature ONLY for 2048-, 3072- and 4096-bit moduli; the
> 1024- and 8192-bit signatures are refused as `VerifyError::Invalid`. The
> window is two dependency constants met on the verify path: `ssh-key
> 0.6.7` refuses a modulus under `RsaKeypair::MIN_KEY_SIZE` (2048 bits) in
> its `TryFrom<&RsaPublicKey> for rsa::RsaPublicKey`, and `rsa 0.9.10`
> refuses one over `RsaPublicKey::MAX_SIZE` (4096 bits) in
> `RsaPublicKey::new`; both surface as `ssh_key::Error::Crypto`, which the
> broker maps to `Invalid`. Two consequences. (a) A fleet sshd whose RSA
> host key is outside the window (OpenSSH's own bounds are 1024
> (`SSH_RSA_MINIMUM_MODULUS_SIZE`) to 16384 bits) has its
> `session-bind@openssh.com` refused as `bind_signature_invalid`, so the
> connection stays UNBOUND and a grant with `allow_unbound_destination =
> false` refuses the signature — fail-closed, and the row names the wrong
> class: "does not verify" where the truth is "cannot check". (b) The
> `publickey-hostbound-v00@openssh.com` channel is UNAFFECTED — it only
> parses and fingerprints the host key — so the same sshd still proves its
> destination to a ≥ 8.9 client through the signed bytes.
> **Trigger:** a `bind_signature_invalid` row from a real sshd in the
> gortyn/3.4 dogfood, or a fleet host provisioned with an RSA host key
> over 4096 bits (some hardening guides recommend 8192).

## Shape of the fix

Small and local to `hostkey.rs`: read the modulus bit length from the
parsed key (`ssh_key::public::RsaPublicKey::n`) BEFORE the signature is
checked and refuse outside 2048..=4096 with the "cannot check" class —
`VerifyError::UnsupportedSignatureAlgorithm` is the existing variant of
that class; a dedicated `UnsupportedKeySize { bits }` would be more
honest — so the audit reason becomes `bind_signature_unsupported` and a
forged bind is never confused with an unusual key. Widening the window
itself means reaching `rsa::RsaPublicKey::new_with_max_size` directly
(the ed25519-dalek precedent: the broker already reaches past `ssh-key`
for the strict verify) and weighing the cost of a 16384-bit verification
on the bind path; 1024-bit keys should stay refused — OpenSSH itself only
refuses BELOW 1024 (`RequiredRSASize` defaults to 1024), but every current
hardening baseline puts the floor at 2048, and this broker's floor is a
verification limit, not a policy the operator can lower.
