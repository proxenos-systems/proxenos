# future/0063 — YubiKey recovery-signer track (trusted-display is the gate)

> **Status:** Open
> **Kind:** design-input
> **Blocking:** Not blocking — the phone SE root + re-pair (ADR 0014) is
> the shipped posture. This records the standing option of a hardware
> second signer (YubiKey PIV) for recovery/succession, and the ONE design
> gate that decides whether it can ever be more than that: a YubiKey has
> no display, so it signs WHATEVER THE COMPOSER SHOWS IT — the exact
> compromised-composer hole the phone's diff screen exists to close
> (`docs/plan-template.md`'s approval surface; ADR 0030's approval-surface
> block). Any design that hands a screenless token ordinary ceremony
> authority re-opens that hole by construction.

## What makes it format-compatible today

- Device/root signing is P-256/ECDSA with exactly one algorithm per cert
  `format_version` — YubiKey PIV P-256 signs the same curve; no format
  event needed for the signature itself.
- `key_provenance` is an appendable enum (freeze item ⑥): a
  `yubikey_piv`-class provenance value can be added without touching the
  frozen families, and verifier policy already discriminates on
  provenance (`VerifierPolicy`).

## The two roles worth designing (and the one to refuse)

1. **Witness / checkpoint co-signer:** the YubiKey countersigns an
   artifact the PHONE already displayed and signed — it adds a second
   custody factor without ever being the display. Cheap, honest,
   compatible with the approval-surface doctrine.
2. **Succession-only authority, narrowly scoped:** a pre-authorized,
   phone-signed grant of exactly one future act (e.g. "mint a successor
   root ceremony at epoch ≥ N") — the blast radius of blind signing is
   bounded to the act the phone approved in advance, on its own screen.
3. **Refused: ordinary ceremony signer.** A screenless token approving
   membership diffs is a compromised-composer rubber stamp; no amount of
   protocol dresses that up.

Deciding 1 vs 2 (or both) is the mini-ADR; either extends the custody
table in `docs/plan-template.md` terms (generation → transit → storage →
use, all hardware-held).

## Related

- ADR 0014 (trust posture: phone loss is re-pair — what this track would
  soften for succession); ADR 0030 (approval surface; d4's
  confirmation-words rendering — the human-verification vocabulary a
  witness flow would reuse).
- [`0062-icloud-baseline-safety-copy.md`](0062-icloud-baseline-safety-copy.md)
  — the DATA half of recovery; this entry is the AUTHORITY half.
