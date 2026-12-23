# future/0063 — YubiKey recovery-signer track (trusted-display is the gate)

> **Status:** Open
> **Kind:** design-input
> **Blocking:** None (operator, 2026-12-23, rr-recheck-gates-2): a design note. It was hoisted
> 2026-10-06 to the track factor-xplat (T5) of the release-readiness PRD
> (docs/prds/release-readiness/README.md) for role 3 (runtime approval, ADR 0034), which
> gortyn/phase-7 shipped; roles 1 and 2 stay design input. Was recorded as not blocking — the phone SE
> root + re-pair (ADR 0014) is the shipped posture. This records the standing
> option of a hardware second signer (YubiKey PIV) for recovery/succession, and
> the ONE design gate that decides whether it can ever be more than that: a
> YubiKey has no display, so it signs WHATEVER THE COMPOSER SHOWS IT — the exact
> compromised-composer hole the phone's diff screen exists to close
> (`docs/plan-template.md`'s approval surface; ADR 0030's approval-surface
> block). Any design that hands a screenless token ordinary ceremony authority
> re-opens that hole by construction.

## What makes it format-compatible today

- Device/root signing is P-256/ECDSA with exactly one algorithm per cert
  `format_version` — YubiKey PIV P-256 signs the same curve; no format
  event needed for the signature itself.
- `key_provenance` is an appendable enum (freeze item ⑥): a
  `yubikey_piv`-class provenance value can be added without touching the
  frozen families, and verifier policy already discriminates on
  provenance (`VerifierPolicy`).

## The three roles worth designing (and the one to refuse)

1. **Witness / checkpoint co-signer:** the YubiKey countersigns an
   artifact the PHONE already displayed and signed — it adds a second
   custody factor without ever being the display. Cheap, honest,
   compatible with the approval-surface doctrine.
2. **Succession-only authority, narrowly scoped:** a pre-authorized,
   phone-signed grant of exactly one future act (e.g. "mint a successor
   root ceremony at epoch ≥ N") — the blast radius of blind signing is
   bounded to the act the phone approved in advance, on its own screen.
3. **Runtime approval, consumption-only:** the YubiKey confirms a human
   is present at the moment an agent hits a boundary, spending one unit
   of an allowance the PHONE already displayed and signed in advance —
   the class of act, the principal, the budget, the expiry. Same
   bounded-blast-radius argument as role 2, moved from succession to
   runtime: the token never decides *what* may happen, only *that it is
   happening now, with someone here*. It cannot unblock an act no
   allowance anticipated; that is a policy change and policy changes
   need the display. Formalized in ADR 0034.
4. **Refused: ordinary ceremony signer.** A screenless token approving
   membership diffs is a compromised-composer rubber stamp; no amount of
   protocol dresses that up.

**The rule underneath all three: direction of authority change.** A
screenless factor is safe wherever a swapped artifact could not
escalate. That is true in two places and nowhere else — when the act
only *consumes* something the phone pre-approved (roles 2 and 3), and
when the act only *reduces* authority at all (revoke, remove, deny,
kill), where the worst case of a substituted artifact is revoking more
than intended: recoverable, never escalation. It is NOT effort that
separates the tiers. PIN + touch is a stronger *authentication* tier —
it defends a stolen token — and the same *approval* tier as touch
alone, since a PIN establishes possession and knowledge and nothing
whatever about whether the human understood the artifact. Any ladder
ordered by factor count is asserting that enough ceremony makes blind
signing sighted.

The asymmetry that follows, and the one worth building in: **a
screenless factor may SET a reduction; only a trusted display may LIFT
one.** Emergency revocation is cheap, un-revocation is deliberate.
`future/0097` builds the fleet revocation path on exactly this.

Deciding 1 vs 2 vs 3 (or any combination) is the mini-ADR — ADR 0034
proposes 3; each extends the custody table in `docs/plan-template.md`
terms (generation → transit → storage → use, all hardware-held).

## Related

- ADR 0014 (trust posture: phone loss is re-pair — what this track would
  soften for succession); ADR 0030 (approval surface; d4's
  confirmation-words rendering — the human-verification vocabulary a
  witness flow would reuse).
- [`0062-icloud-baseline-safety-copy.md`](0062-icloud-baseline-safety-copy.md)
  — the DATA half of recovery; this entry is the AUTHORITY half.
- ADR 0034 (runtime human approval — role 3, the two-tier ladder, and
  PIN as a blast-radius gate rather than an approval tier);
  `future/0097` (fleet revocation at the screenless tier, and the
  set-vs-lift asymmetry).
- The release-readiness T8 PRD
  ([`t8-free-relay-tier.md`](../prds/release-readiness/t8-free-relay-tier.md)
  §D3, the purchase binding): a successor grant should also authorize the
  entitlement rebind (the uncounted path).
