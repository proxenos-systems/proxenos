# ADR 0014 — Trust posture: hardware-rooted v2 launch, seed-escrow recovery reserved

> **Status:** Accepted
> **Date:** 2026-06-24
> **Related:** [ADR 0011](0011-device-cert-format-and-trust-chain.md) (this ADR
> **builds on** decision 2's reserved chain-depth ≥ 2 and decision 4's software-root
> case — it does **not** amend them: hardware-only v2 is the depth-1 prosumer default
> 0011 already specifies, and the reserved depth ≥ 2 is the hook the deferred recovery
> mode will use), [ADR 0012](0012-zero-knowledge-boundary.md) (the v2 coordinator
> cache **reserves schema room** for a future recovery counter/epoch so resume-on-
> recovery is additive, not a migration — a forward requirement, not a decision
> change), [ADR 0010](0010-coordinator-open-closed.md) (recovery, when built, is
> AGPL/zero-knowledge-critical), [ADR 0005](0005-defer-mesh-to-v2.md) (mesh is v2),
> `future/0035` (**the seed-escrow recovery mechanism — designed there, deferred,
> built on demand; this ADR is its gating decision**), the mesh architecture threads
> (the phone-rooted CA; the Fable 5 review's untrusted signed-state cache).

## Context

ADR 0011 makes the device signing key a **non-extractable P-256 key in the secure
element** (decision 1, 4); the mesh trust design recovers from phone loss via a
**seed phrase**. These collide — you cannot seed-derive a non-extractable enclave
key, the key has no exportable material, which is the point of the property. The
resolution is to separate the **root of authority** (seed-derived, software,
recoverable) from the **operational signer** (enclave-bound, per 0011). But that
separation is **not free** and **not a forced move**: it relocates the catastrophic
secret from a hardware-bound, remotely-unexfiltratable enclave key to **twenty-four
words that can be photographed, phished, or accidentally cloud-synced.** Against the
attacker who dominates real compromise — remote, not physical — a mnemonic is
**easier** to steal than a Secure Enclave key. So a seed is **not a security upgrade;
it is a recovery escrow that widens the attack surface.**

For **this product's users**, that reframing decides the default. They self-select on
sovereignty: they run a local-first, default-deny, phone-rooted broker specifically to
keep credentials and inference off other infrastructure — they have **revealed a
preference for control over convenience.** Defaulting them into a remotely-stealable
master key inverts the preference they expressed by choosing the product. And the
population is genuinely **split**: a fraction wants maximal security and accepts "lose
the phone, re-pair the mesh" as the honest cost of hardware-bound keys; a fraction
wants phone-rooted convenience to survive phone loss and will accept the seed's cost.
Neither is wrong; a single mandatory posture mis-serves one of them.

Therefore: **v2 ships hardware-rooted only.** Seed-escrow recovery is **structurally
reserved** (so adding it later is not a one-way door), its **mechanism is fully
designed but deferred** (`future/0035`), and it is **built on demonstrated demand**,
not speculatively — for a two-month-old product with no users, the demand for recovery
is better signal than choice-data from users offered a fork they may misread. The
one-way doors decided **now**, before any cert is fielded, are: the launch posture,
the format/cache reservation that keeps recovery cheap to add, and the **framing
principle** for the recovery fork (decided now so it is not mis-built later).

## Decision

### 1. v2 launch posture: hardware-rooted, depth-1, no escrow

v2 ships with the **enclave operational key as the root** — the depth-1 prosumer
default ADR 0011 decision 2 already specifies. The signing key is **non-extractable
and hardware-bound**; there is **no seed phrase and no escrow** in v2. This is the
**honest sovereign default** for this population: nothing exists that can be remotely
exfiltrated to forge mesh trust.

- **Phone loss = re-pair the mesh, as a first-class, stated outcome — not a failure.**
  The lost phone was the root CA; the user sets up a **new phone as a fresh root**
  (new enclave key) and re-pairs each device (laptop, GPU hosts) to it, producing new
  device certs, a new allocation table, and re-established naming under the new root.
  The old mesh identity is gone. This outcome is **designed deliberately** in the
  onboarding phase and **presented honestly** — "lose your phone, re-pair" is the
  correct cost of hardware-bound keys, the recovery-less posture turned into a stated
  feature for sovereignty users, not a gap.
  A re-pair changes the mesh's root. A relay purchase bound to the old root moves to
  the new one through entitlementd's counted, restore-only rebind (release-readiness
  T8 PRD, D3); a succession the old root signed moves it uncounted.

### 2. Seed-escrow recovery is structurally reserved, not shipped

The format and cache are reserved so that **adding recovery later is a per-user
opt-in, never a fleet-wide re-pair or a format break:**

- **Depth ≥ 2 stays reserved (ADR 0011 decision 2, 4).** The deferred recovery mode
  is depth-2 (`recovery-root → operational-CA → device`); 0011 already reserves the
  `chain_depth` + issuer-chain structure and specifies a validator that accepts **any
  valid chain (depth 1 or N)**. So a future recovery-mode user's certs are
  **expressible and verifiable in cert-format-v1 as committed** — no format change.

  > ⚠ **Tightened at byzantion/1.2 (the cert-format freeze):** the frozen v1
  > verifier enforces `chain_depth == 1`; depth-2 recovery certs require a future
  > `format_version` that defines the intermediate shape (ADR 0016 item ⑦). The
  > reservation stands and the upgrade is additive (no re-pair, no field change),
  > but "verifiable in cert-format-v1 as committed" no longer holds as written —
  > budget a `format_version` bump + verifier upgrade for the recovery mode.
- **The v2 coordinator cache reserves schema room for a recovery counter/epoch.** This
  is the **one forward-compat obligation v2 carries for recovery**: when the cache is
  built (coordinator phase, holding revocation + allocation per ADR 0012), it
  **reserves a field for a future monotonic recovery counter/epoch**, so resume-on-
  recovery is an additive value later, not a schema migration. The resume *logic*
  itself defers to `future/0035`.
- **The hardware-only → seed-escrow upgrade is a per-user opt-in.** A v2 hardware-only
  user who later wants recovery does a **per-user upgrade** (re-issue their operational
  key under a freshly-provisioned recovery root — the same machinery as compromise
  recovery in `future/0035`), affecting **only their devices**, never the fleet. This
  is what makes the deferral cheap and is recorded so it is not mistaken for a one-way
  door.

### 3. The recovery posture, when introduced, is a required security-critically-framed fork (forward-binding)

This pins the framing **now** so the deferred mode is not mis-built or re-litigated.
When seed-escrow recovery is introduced (`future/0035`), posture selection becomes a
**required onboarding fork**, governed by these rules:

- **Required and informed — no silent default, no "set up later."** The user makes an
  explicit choice at onboarding; neither posture is pre-selected (any default leaks an
  opinion on a legitimately personal trade), and there is **no deferred path** (a
  later opt-in would strand the depth-1-vs-depth-2 structural decision in a mutable
  state, which provisioning must pin).
- **Framed as a posture trade, not a security ladder.** The polarity is fixed and is
  the inverse of the naive reading: **hardware-bound = higher-security / no-recovery**
  (nothing to steal remotely; lose the phone, re-pair); **recoverable = higher-
  recoverability / lower-security** (survives phone loss; **holds a phrase that
  restores the mesh and must be protected like a master key**). The recoverable option
  **must state its cost out loud**, because its natural name ("recovery phrase")
  advertises only its benefit and reads as the *safer* choice while being the
  surface-widening one.
- **The framing is security-critical.** Mislabeling the seed as the secure option is a
  **security bug** — it steers exactly the security-motivated users toward the
  surface-widening choice under the belief they are hardening. The fork's wording,
  framing, and friction therefore **require explicit security review** and must
  **resist the reflex to pick whichever sounds safer.** Same status as the
  destruction-assertion gate in `future/0035`.

v2, having only hardware-rooted trust, **presents no such fork.** This decision binds
the fork's design for when the mode ships.

### 4. The seed-escrow mechanism is deferred to `future/0035`, frozen-on-build, demand-validated

The full recovery mechanism — the two-tier model, the HKDF recovery-root derivation,
the anchoring/validity rules, the loss/compromise split and its revoke-when-unsure
destruction-assertion gate, the verified-restore lever, the threat-relocation, the
counter resume logic and its withholding limitation — is **designed in `future/0035`
but not built in v2.**

- **Demand-validated build trigger.** It is built when **demonstrated demand**
  surfaces (the GitHub Discussions support surface / the GPU-tester cohort asking, in
  substance, "how do I recover after losing my phone"), **not speculatively.** Shipping
  hardware-only first makes that demand the experiment — strictly more informative than
  choice-data from a fork users may misread.
- **Derivation freezes on build, not now.** The recovery-root derivation in
  `future/0035` is a **candidate** construction; its irreversibility clock starts only
  when the **first production seed derives** under it, and **building the mode is the
  last opportunity to revise it.** This is deliberate — it avoids freezing a one-way-
  door construction without implementation feedback.

## Consequences

- **v2 ships the honest sovereign default.** "Lose your phone, re-pair the mesh" is a
  **stated, chosen outcome**, aligned with why this population chose the product; the
  recovery-less-launch concern is resolved by reframing it as a feature, not a gap.
- **No catastrophic seed by default.** The deepest objection to the prior design —
  handing every sovereignty-motivated user a remotely-stealable master key — is
  **resolved**: no user holds a seed unless they later opt in.
- **No strand-cohort.** The mandatory verified-restore lever existed because the prior
  scope provisioned a recoverable structure while risking users who never recorded
  their seed. **There is no seed in v2, so nothing to strand;** the lever re-enters
  only with the deferred mode, only for opt-in users.
- **Premature derivation freeze is resolved.** Freezing moves to build-time (decision
  4), so the one-way-door construction is ratified **with** implementation feedback.
- **One forward-compat obligation, everything else defers.** v2 must only **reserve the
  cache counter/epoch schema field** (decision 2); all other recovery work is
  `future/0035`.
- **Monetization signal, free.** The posture axis (sovereignty vs convenience-that-
  survives-loss) is the **same axis** as the free-core-vs-Mesh-subscription split, and
  recovery leans on the coordinator cache (convenience infrastructure) — a candidate for
  above the commercial line. **Recorded as signal, not a pricing decision:** hardware-
  only-first lets demand for the mode inform whether recovery belongs in the paid tier
  before anything is priced.
- **The deferral is known-cheap.** Format-level reservation (decision 2) means adding
  recovery later is a **per-user opt-in upgrade**, not a re-pair — the property that
  makes deferring safe rather than a deferred one-way door.
- **Downstream.** The **coordinator phase** reserves the cache counter/epoch schema
  field (decision 2). The **onboarding phase** designs the hardware-only flow,
  including the **first-class "re-pair on loss" outcome** (decision 1). The
  **seed-escrow mechanism** is `future/0035`, built on demand (decision 4).
- **Pre-commit gates retired.** This re-scope **removes** the "ratify frozen-forever
  derivation constants before commit" gate (deferred to build) and **collapses** the
  0011/0012 pointer edits from decision-amendments to additive see-also lines (this
  ADR no longer amends either).

**Named invariants added to `architecture/invariants.md` (v2-active):** *v2 trust is
hardware-rooted — the enclave operational key is the root (depth-1); there is no escrow
secret*; *phone loss is re-pair, a first-class stated outcome*; *seed-escrow recovery is
reserved (depth ≥ 2 + a reserved cache counter/epoch field) and deferred to
`future/0035`, built on demand*. **(Deferred, ship with the mode):** the recovery-mode
invariants (recovery-root is the root of authority; the seed is the catastrophic
secret; anchoring + validity; counter resume; coordinator-is-not-a-recovery-factor)
ship with `future/0035`.

## Alternatives considered

- **Ship both postures at launch, measure which users pick.** Rejected — it builds the
  entire seed-escrow apparatus **to discover whether anyone wants it**, partly defeating
  the purpose; choice-data (what users click when offered options they may misread) is
  **weaker signal than demand-data** (whether the phone-loss problem is even raised).
  Hardware-only-first makes **demand itself the experiment**, at far lower build cost for
  a no-users product.
- **Universal seed-escrow default (the prior folded scope).** Rejected — hands **every**
  sovereignty-motivated user a remotely-stealable master key by default, the deepest
  objection in the design review, **inverting the population's revealed preference.**
- **Seed-as-opt-in-"higher-security" (the initial framing).** Rejected as **mis-
  polarized** — the seed is **lower-security / higher-recoverability**; labeling it the
  secure option steers security-motivated users to the surface-widening choice under the
  belief they are hardening. The fork must be a **posture trade, not a security ladder**
  (decision 3).
- **Defer recovery entirely without reserving the format.** Rejected — *that* would be
  the one-way door (adding depth-2 + a counter to a fielded depth-1-only format is a
  re-pair). Reserving (decision 2) is cheap and is precisely what makes the deferral
  safe.
- **Hardware-only forever, no recovery ever.** Defensible for the purest sovereign
  framing, but **forecloses a real want** (phone-loss survivability) that a fraction of
  the population holds. Reserving + deferring keeps the option **without paying for it
  now**, and lets demand decide whether it is ever built.
