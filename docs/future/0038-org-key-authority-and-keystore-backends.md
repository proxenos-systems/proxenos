# future/0038 — Organizational key authority and non-phone keystore backends

> **Status:** Open
> **Kind:** deferred-feature
> **Blocking:** Demand-triggered stub (no speculative build): the
> organizational key authority (org-custodied root, depth ≥ 2 chains, k-of-n
> operator quorum; phones demote to operator credentials) + non-phone keystore
> backends (TPM 2.0, PKCS#11/HSM, FIDO2/PIV) over the ADR 0016
> provenance/issuer-chain reservations. Ship gate: quorum-loss recovery +
> operator-collusion bounds written down. Entry: a Team/Enterprise design
> partner or repeated phone-root objections.
> **Note:** Deferred — demand-triggered, stub (no speculative build).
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

Keystore trait over {SecureEnclave, StrongBox, Tee, Tpm2, Pkcs11, Fido2Piv},
provenance surfaced per ADR 0016. TPM roots serve machine identities (no user
presence); FIDO2/PIV is the human-portable phone substitute. SEV-SNP/TDX are
confidential-VM substrates, not keystores — out of scope here; relevant later to
attested managed instances (separate track).

## Android keystore tiers (recorded 2026-07-03)

Android fragments into three keystore tiers: software, **TEE hardware-backed**
(KeyMint in TrustZone — near-universal on modern devices), and **StrongBox**
(discrete tamper-resistant SE — minority hardware: Pixels, flagship Samsungs).
A StrongBox-only Android story excludes most of the market, so the anticipated
provenance-token list gains `tee`. Decisions recorded now, before any TEE cert
can exist (the accept/reject posture is effectively one-way once TEE-rooted
certs are fielded — tightening later means fleet re-pair pain):

- **`tee` is its own token — never aliased to `strongbox`.** Provenance is a
  self-attested custody claim (ADR 0016 ⑥); stamping `strongbox` for a
  TEE-resident key would be a false claim. The Android signer requests
  StrongBox first (`setIsStrongBoxBacked`) and stamps what it actually got
  (detected fallback to `tee`).
- **Intended posture: `Production` accepts `tee`** — hardware-resident key
  material (the key never leaves TrustZone), consistent with ADR 0014's
  hardware-rooted line, and the broadest-market default. The custody
  distinction stays honestly visible in the cert for anyone who cares.
- **Recorded future option:** a per-deployment minimum-custody-class knob for
  orgs that demand SE/StrongBox-only roots. Trigger: the first org design
  partner demanding it — this note's own entry criterion.

Token *assignment* (the const + verify arm) waits for the Android signer
milestone — no speculative code. Adding it then is the designed append-only
door (ADR 0016: the field + reject-unknown, not the token list; NOT a
`format_version` bump).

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

## Consumption-side notes (recorded 2026-07-03, post byzantion/1.3)

- **The verifier/supervisor consumption side is single-anchor today.** The format
  reserves multi-authority (issuer identity is a claim resolved against pinned
  anchors; epochs are authority-scoped — ADR 0016 ⑤/⑦), but as built
  `verify_cert` / `AuthorizedSet::from_snapshot` take one `root_public_sec1` and
  the mesh supervisor pins one `root_pub`. A single org root *replacing* the
  phone root is a drop-in; **co-existing** authorities in one mesh (personal+org
  during migration, cross-org federation) need the verifier-holds-a-*set*-of-
  pinned-anchors code change — non-breaking and format-reserved, budgeted here.
- **Root rollover / cross-signing is not a reserved field.** A cert carries
  exactly one `root_sig` and one `issuer_key_sec1`; a cross-signed transitional
  cert is not expressible. The stable-root + rotating-operators topology above is
  the designed route around ever needing rollover; if an org root migration is
  forced anyway, it is a new cert `format_version` (additive — no wire break),
  not reserved-field population. Name this bound in the first design-partner
  conversation.

## Ship gate

Analogous to future/0035's revocation-withholding requirement: does not ship until
quorum-loss recovery and operator-collusion bounds are solved and written down —
what happens when fewer than k operators are reachable, and what k colluding
operators can and cannot do to member devices.

## Entry criteria

First Team/Enterprise design partner, or repeated prospect objection naming
phone-root as the blocker. No speculative build.
