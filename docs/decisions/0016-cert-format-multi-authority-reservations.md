# ADR 0016 — Certificate format reservations for multi-authority, multi-provenance roots

> **Status:** Accepted (2026-07-03). Discharged at byzantion/1.2 (2026-07-03) —
> the seven-item checklist is complete and the freeze declared.
> **Date:** 2026-07-03
> **Amends:** [ADR 0015](0015-mesh-transport-iroh.md) (the format-freeze checklist —
> extended from five items to seven, item ⑤ tightened; 0015 carries the inline
> amended-by note).
> **References:** [ADR 0014](0014-trust-posture-and-recovery-reservation.md)
> (hardware-only v2 trust; the reserved coordinator counter/epoch field);
> [`future/0038`](../future/0038-org-key-authority-and-keystore-backends.md)
> (org key authority, stub).

## Context

ADR 0015 gates certificate fielding on a five-item format-freeze checklist. Design
work on organizational trust roots (customer-hosted key authority; non-phone
keystores: TPM 2.0, PKCS#11/HSM, FIDO2/PIV) surfaced two additional wire-format
one-way doors and one coordinator-schema tightening. None change v1 behavior; all
become wire breaks if absent once production certificates exist. The relay spike
(mesh-phase entry gate) is in progress, so these land before mesh phase fields
any certificate.

## Decision

Extend the freeze checklist from five items to seven, and tighten item 5:

6. **Key-provenance field.** Every certificate carries a closed-enum tag
   identifying the keystore class custodying the subject key. v1 issuers write
   `se` | `strongbox` (`dev_software` permitted in dev/test builds, never accepted
   by production verifiers). Verifiers MUST reject values outside their known set
   — fail closed. Anticipated future values (informative only; finalized in
   future/0038): `tee`, `tpm2`, `pkcs11`, `fido2`, `piv`. The one-way door is the
   field's existence and the reject-unknown semantics, not the token list.

   > ⚠ **Token-list note (2026-07-03):** the original anticipated list missed the
   > Android **TEE** tier (hardware-backed KeyMint without a discrete SE — the
   > majority of Android devices; StrongBox is minority hardware). `tee` joins
   > the anticipated values with its OWN token — never aliased to `strongbox`
   > (provenance is a self-attested custody claim) — and the intended posture is
   > recorded before any TEE cert can exist: `Production` accepts `tee`
   > (hardware-resident key material, ADR 0014-consistent); a per-deployment
   > minimum-custody-class knob is the recorded future option. Details + the
   > Android signer stamping rule in future/0038.

   > ⚠ **Clarified by the byzantion/1.2 spec (2026-07-03):** the provenance
   > field describes the custody class of the **issuing** key — the key whose
   > signature is on the cert, self-attested by the signer — not the certified
   > subject keys. A v1 DeviceCert certifies only Ed25519 keys (transport +
   > capability), which no secure element reliably implements (ADR 0011's P-256
   > rationale) and which are software-resident by design, so the "subject key"
   > wording above cannot hold; "v1 issuers write `se`|`strongbox`" — the phone
   > keystores — was already the issuer-custody reading. In a depth-≥2 chain
   > each link describes its own signer, so the walk learns custody at every
   > level. "Dev/test builds" is realized as an explicit runtime verifier
   > policy (`Production` never accepts `dev_software`) — the byzantion/phase-1
   > PRD M1.2 spec carries the mechanism.

7. **Issuer-chain structure.** Certificates encode an issuer reference
   (self-rooted, or an authority key ID) and verifiers walk the chain to a trusted
   root rather than hard-assuming a flat, self-issued topology. v1 always writes
   depth-1 self-rooted; the chain-walk path is exercised trivially at depth 1.
   This is what lets an organizational authority later sit above device
   certificates without a format break.

5 (tightened). **Authority-scoped epochs.** The snapshot-scoped epoch versioning
   of item 5, and the counter/epoch schema field reserved in the coordinator cache
   per ADR 0014, key by issuing authority rather than globally. Organizational
   revocation epochs must not collide with personal-root epochs. v1 has exactly
   one authority per mesh (the phone root), so behavior is unchanged.

## Consequences

v1 wire behavior is identical: depth-1, phone-SE/StrongBox provenance, single
authority. Verifiers gain two small code paths (enum check, chain walk) that are
cheap while unexercised and impossible to retrofit later. Old verifiers fail
closed against future root classes until upgraded — intended. future/0038 becomes
implementable without a certificate format revision. The relay spike proceeds
unblocked; certificate fielding remains gated on the full seven-item checklist.
