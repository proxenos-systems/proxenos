# future/0038 — Organizational key authority and non-phone keystore backends

> **Status:** Deferred — demand-triggered, stub (no speculative build).
> **Date:** 2026-07-03
> **Depends on:** [ADR 0016](../decisions/0016-cert-format-multi-authority-reservations.md)
> (provenance field, issuer chain, authority-scoped epochs).
> **Related:** [ADR 0014](../decisions/0014-trust-posture-and-recovery-reservation.md)
> (hardware-only trust); [`future/0035`](0035-seed-escrow-recovery.md) (recovery);
> [`future/0034`](0034-ee-tier-and-scale-storage.md) (EE).

## Problem

Two inverse personas fall outside phone-rooted trust. (1) Organizations whose
principals refuse any individual's phone as the mesh root — the root must be
org-custodied, survive personnel changes, and admit auditable control. (2)
Individuals without SE/StrongBox-class mobile hardware who want a hardware root
via TPM or a portable authenticator.

## Sketch

Keystore trait over {SecureEnclave, StrongBox, Tpm2, Pkcs11, Fido2Piv}, provenance
surfaced per ADR 0016. TPM roots serve machine identities (no user presence);
FIDO2/PIV is the human-portable phone substitute. SEV-SNP/TDX are confidential-VM
substrates, not keystores — out of scope here; relevant later to attested managed
instances (separate track).

Org authority: single Rust binary + SQLite, same operational aesthetics as proxd.
Functionally HGS-shaped — attestation intake plus certificate mint / key release
against policy — without the AD and clustering sprawl. Org root key lives in
server-custodied hardware (TPM 2.0 with PCR-bound auth policy, or PKCS#11; YubiHSM
2 as the cheap credible option).

Topology: org root issues device certificates (depth ≥ 2 per ADR 0016). Phones
demote from root to operator credentials; revocation, policy change, and device
admission require k-of-n operator quorum. Offboarding revokes an operator instead
of re-keying the mesh. This topology is itself the org recovery story (re-admit a
member's replacement device under policy), which keeps future/0035 scoped to the
personal tier.

## Ship gate

Analogous to future/0035's revocation-withholding requirement: does not ship until
quorum-loss recovery and operator-collusion bounds are solved and written down —
what happens when fewer than k operators are reachable, and what k colluding
operators can and cannot do to member devices.

## Entry criteria

First Team/Enterprise design partner, or repeated prospect objection naming
phone-root as the blocker. No speculative build.
