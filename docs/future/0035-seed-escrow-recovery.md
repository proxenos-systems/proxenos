# future/0035 — Seed-escrow recovery (the deferred two-tier mechanism)

> **Status:** Open
> **Kind:** deferred-feature
> **Blocking:** Not blocking v1.0/v1.x/v2.0-launch (ADR 0014: v2 ships
> hardware-rooted, this is reserved via ADR 0011 depth ≥ 2 + a cache
> counter/epoch field). The design-complete two-tier seed-escrow recovery
> mechanism (RR→OC, anchoring/validity, loss/compromise split +
> destruction-assertion gate, candidate HKDF derivation frozen at first
> production derivation); built on demonstrated phone-loss-recovery demand.
> Open item the build must solve: revocation withholding.
> **Note:** Deferred — design-complete, build on demonstrated demand.
> **Gated by:** [ADR 0014](../decisions/0014-trust-posture-and-recovery-reservation.md)
> (decides hardware-rooted v2 launch, reserves the structure this mechanism uses,
> binds the posture-fork framing, and defers this mechanism here).
> **Date:** 2026-06-24
> **Build trigger:** demonstrated demand for phone-loss recovery (GitHub Discussions /
> GPU-tester cohort), **not speculative**. See ADR 0014 decision 4.
> **Related:** [ADR 0011](../decisions/0011-device-cert-format-and-trust-chain.md)
> (this is the software-root case 0011 decision 4 specifies, and applies decision 1's
> identity-≠-keys to the issuer; it consumes 0011's reserved chain-depth ≥ 2),
> [ADR 0012](../decisions/0012-zero-knowledge-boundary.md) (preserves the boundary;
> uses the reserved cache counter/epoch field; coordinator-as-recovery-factor is
> rejected to keep the boundary), the release-readiness T8 PRD
> ([`t8-free-relay-tier.md`](../prds/release-readiness/t8-free-relay-tier.md)
> §D3, the purchase binding): the BASIC/paid entitlement binding keys on the
> stable root identity (RR), so OC rotation needs no rebind.

> **Renumbered to 0035** at the v1.0/phase-11 merge (one past the then-highest, 0034);
> originally drafted as 0032, which main's Windows-native deferrals took first.

## Why this exists and why it is deferred

The enclave key is non-extractable; a seed cannot derive it. Recovery therefore needs
a **separate, seed-derived root of authority** above the hardware operational signer.
ADR 0014 establishes that this escrow **widens the attack surface** (a mnemonic is
remotely stealable; an enclave key is not) and is therefore a **recoverability-for-
security trade**, not a security upgrade — so v2 ships hardware-only and this mechanism
is an **opt-in mode built on demand.** The design is captured here in full so the work
is not lost and so the format reservations in ADR 0014 are correct; nothing here ships
until the build trigger fires.

This document holds the **mechanism**; ADR 0014 holds the **decisions** (launch
posture, reservations, the posture-fork framing). Where they overlap, ADR 0014 governs.

## The mechanism

### 1. Two-tier trust: seed-derived recovery root (RR) above the enclave operational CA (OC)

- **RR** — a **P-256 keypair derived deterministically from a BIP-39 seed**, in
  software (it must be reconstructible from the mnemonic). It is the **root of
  authority**: defines the mesh's stable root identity, exercised rarely (onboarding;
  recovery), ideally never persisted between uses. This is ADR 0011 decision 4's
  software-root case (P-256 / RFC 6979).
- **OC** — the **non-extractable enclave key** (ADR 0011), the day-to-day CA, **certified
  by RR** at an epoch.
- Applies ADR 0011 decision 1 one level up: RR is the stable identity, OC is a rotatable
  attribute. **Phone loss is OC rotation under a surviving RR**, not loss of mesh
  identity. The chain is **depth-2** (`RR → OC → device`), inside 0011's reserved
  headroom.

### 2. Anchoring + validity rules (the recovery-continuity behavior)

- **Anchoring:** devices **pin RR** and **accept any RR-signed OC cert — including a
  future-epoch one never seen — delivered via the untrusted cache**, safe because the
  cache **cannot forge RR's signature** (ADR 0012). Pinning OC instead would strand
  devices on rotation.
- **Validity:** a device cert is valid **iff** it chains to RR through an OC at **epoch ≥
  the revocation-counter floor.** Anchoring + validity compose to give both recoveries
  (§4).
- (In v2 hardware-only, neither rule is active — there is no RR; devices pin the
  enclave root and re-pair on loss, per ADR 0014 decision 1. These rules turn on with
  this mode.)

### 3. Recovery-root derivation — CANDIDATE, freezes at first production derivation

Per ADR 0014 decision 4, this is **not frozen now**; it freezes when the first
production seed derives, and **the build is the last opportunity to revise it.** Ratify
the exact constants before any production key derives, and ship conformance test vectors
+ the bias analysis with the implementation.

Candidate construction (seed → P-256 scalar):
- **Mnemonic:** BIP-39, **24 words (256-bit)**.
- **Mnemonic → seed:** BIP-39 (PBKDF2-HMAC-SHA512, 2048 iters; salt `"mnemonic"` ‖
  optional-passphrase) → 64-byte seed. The optional **BIP-39 passphrase** is the
  seed-hardening lever (§6).
- **Seed → scalar:**
  - `PRK = HKDF-Extract(salt = "proxenos-mesh-recovery", IKM = seed)` (HMAC-SHA256).
  - `OKM = HKDF-Expand(PRK, info = "proxenos/recovery-root/p256/v1", L = 48)` — 48 bytes
    = 128 bits of headroom over the order, bias < 2⁻¹²⁸. The `info` label is the
    derivation-version hook (a new construction is a new label, never two live).
  - `d = big-endian(OKM) mod n`; `d == 0` ⇒ defined failure. `Q = d·G`.
- **Conformance:** Rust (`hkdf`+`p256`) / Swift (CryptoKit `HKDF`) / Kotlin **must**
  produce byte-identical scalars; ship test vectors (a divergence is silent, not a
  catchable bug).
- **Rationale (vs SLIP-0010 / RFC 9380 / naive-hash):** RR is single-purpose, so an HD
  tree is unused apparatus; HKDF + wide-reduce is short, ubiquitous-primitive, audit-
  able, with a clean version hook. Citability is the deferred cost — **commit the bias
  analysis + RFC 5869 / wide-reduce citations** at build so it arrives documented, not
  analyze-from-scratch. Re-evaluate SLIP-0010 if multiple seed-derived keys ever become
  needed or a near-term external review makes citability dominate.

### 4. Counter continuity and the loss/compromise split

The **monotonic counter** lives in ADR 0012's signed-state cache (in the field ADR 0014
decision 2 reserves at v2). On recovery RR re-certifies OC at **epoch N+1**; the counter
**resumes above its last value**; the coordinator **rejects re-certification at epoch ≤
last seen** (rollback protection). RR is the continuity that closes the self-brick.

Redistribution **forks on why recovery happens** (the fork created by non-extractability):
- **Lost / destroyed phone (common).** OC_old's key is gone but **never leaked** — so it
  need **not** be revoked; existing device certs stay valid; redistribution **collapses
  to publishing OC_new's RR-signed cert through the cache** (anchoring rule), devices pick
  it up for future ops. **No re-issue, no flow — free.**
- **Stolen phone (rare).** A thief can't extract OC_old but might **use** it past the gate,
  so OC_old is **revoked** (advance the floor past its epoch), invalidating its device
  certs, which are **re-issued under OC_new** (a same-device-ID rotation, ADR 0011
  decision 1). The **per-device choreography** (re-approval, same-device proof, ordering)
  is the genuinely flow part.

**Cheap-path gate (revoke-when-unsure).** The free loss-path is available only behind an
**affirmative destruction assertion** ("I am certain this device is destroyed or
permanently lost, not stolen"); anything short routes to revoke-and-re-issue. This makes
the model a **superset of uniform-revoke** — only a **confidently-wrong** user is exposed.
**The gate's exact wording is load-bearing security UX, security-reviewed, must resist
reflexive click-through** (same status as ADR 0014 decision 3's posture-fork framing). If
it fails to filter, the residual is a confidently-misclassified compromise leaving OC_old
live — **bounded and recoverable** (RR was never on the phone, so revoke-and-re-issue
fully evicts; the WireGuard data path is separate X25519 keys, so no retroactive
plaintext — exposure is a trusted rogue peer for the detection window), but real.

### 5. Onboarding for this mode

- **Posture fork first** — per ADR 0014 decision 3 (required, informed, no silent default,
  security-critically framed; recoverable = lower-security/higher-recoverability holding a
  master-key-grade phrase).
- **Verified-restore lever (mandatory in this mode).** Onboarding **must round-trip the
  derivation** — re-derive RR from the entered seed and verify — not merely display the
  phrase, so the seed is **retained** and the recoverable structure is actually
  recoverable. (Has no counterpart in hardware-only, which has no seed.)

### 6. Threat model and rejected hardening

The catastrophic secret is the **seed** (anyone with it mints a new OC and assumes the
mesh) — clean separation: enclave protects **operational compromise**, seed backup
protects **device loss**. Seed handling is display-once + verified-restore + offline +
never-transmitted + never-stored-unencrypted.
- **Rejected: coordinator-as-recovery-factor** (seed + coordinator-held factor) — drags
  the coordinator into the authority path, breaching ADR 0012. **Permitted: optional
  BIP-39 passphrase** — hardens the seed without the coordinator.

### 7. The opt-in upgrade path (hardware-only → seed-escrow)

A v2 hardware-only user adopting this mode provisions an RR (seed generated, verified-
restored), re-issues their current OC **under** the new RR, and redistributes — a **per-
user** operation (the user's own devices), **never a fleet re-pair.** This is what makes
ADR 0014's deferral cheap.

## Recorded limitation (carried into the build)

**Revocation withholding (the genuinely unsolved problem).** Compromise-case revocation is
delivered through the untrusted cache, so a malicious/unavailable coordinator can
**withhold** the advanced floor from a device, leaving it trusting OC_old past compromise
(classic CRL distribution). Monotonicity prevents **rollback**, not **withholding.** This
is distinct from — and worse than — the loss-path availability dependency (a benign delayed
publish): withholding affects the **security** timeline of an **active compromise.**
Mitigation is the monotonic floor plus a **delivery design** (e.g. freshness / heartbeat on
the signed state) that **this build must solve.** It is the open problem this mechanism
inherits, and the reason the structure (ADR 0014) ships before the mechanism: it is flow,
not format.

## Build checklist (when demand fires)

1. Ratify and freeze the §3 derivation constants; ship conformance test vectors + bias
   analysis/citations.
2. Implement the §4 counter resume logic against the cache field ADR 0014 reserved.
3. Implement the §2 anchoring + validity rules in the validator.
4. Design + security-review the §4 destruction-assertion gate and the ADR 0014 decision 3
   posture fork (resist click-through).
5. Implement §5 verified-restore and §7 the opt-in upgrade.
6. **Solve withholding delivery** (the recorded limitation) before shipping the
   compromise path.
