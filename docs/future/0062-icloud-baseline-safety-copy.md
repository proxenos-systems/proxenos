# future/0062 — built-in baseline safety copy (iCloud or other provider)

> **Status:** Open
> **Kind:** design-input
> **Blocking:** After 1.0 (operator, 2026-12-23, rr-recheck-gates-2), in the track ux-phone (T3,
> pass 2) of the release-readiness PRD
> (docs/prds/release-readiness/README.md, hoisted 2026-10-08). Was recorded as
> not blocking — post-B4 (the epoch-18 transition, ADR 0030),
> baseline loss WITHOUT root loss costs a full fleet re-enrollment: the
> deliberate d9 identity-reset path (new UUIDs, every grant re-issued),
> with no trust-the-composer shortcut. Today's mitigation is the runbook's
> manual rule — back up the whole phone AFTER each ceremony; restore only
> from a backup taken at the current epoch. A backup does not save the root
> itself: in the drill of 2026-09-30 a restored root could not sign. This
> entry is the sanctioned AUTHENTICATED-RESTORE realization that makes
> "rare, loud" also cheap again: an in-app safety copy of the Baseline
> written at ceremony close. Operator-flagged at the epoch-18 close that
> this should be BUILT-IN (iCloud or another provider), replacing the
> manual full-device backup as the recovery story.

## Shape

- **What escrows:** the `Baseline` (members, petname map, tombstones,
  replay-digest ledger) + the `ceremony-baseline-anchor`. Public-ish
  fleet metadata plus phone-side names — no key material (the SE root
  never leaves hardware and is NOT recoverable this way; root loss stays
  re-pair, ADR 0014).
- **When:** written at ceremony close, after the artifacts persist —
  the same moment the runbook's backup sentence fires today.
- **Monotonic escrow:** the copy only ever advances (epoch, ledger set,
  tombstone set) — a provider-side rollback must be detectable the same
  way a local one is.
- **Restore flows through the existing guards, never around them:** the
  d16 store anchor (monotonic high-water refusal) and the d5
  `installed_epoch` floor stay the gates; a restored copy older than the
  fleet SURFACES as a refusal, exactly like any other rollback. Restore
  is an identity EVENT (loud, confirmed), never a silent merge.

## The mini-ADR this needs before building

CloudKit private DB vs iCloud-synchronizable keychain items vs an
operator-chosen provider (export-to-Files):

- Synchronizable keychain is the smallest diff but couples restore to
  Apple-account state and is invisible/undebuggable when it half-works.
- CloudKit gives explicit records + change tokens (natural monotonic
  escrow) but adds an entitlement + container and REQUIRES deciding the
  Advanced Data Protection posture (with ADP off, Apple holds decryptable
  copies of what is, in effect, the fleet's naming + membership history).
- A provider-agnostic encrypted export (age/passphrase to Files/any
  cloud) keeps custody with the operator at the cost of one more manual
  step — which is the failure mode this entry exists to remove.

Whichever wins: the runbook sentence stays true (a copy older than the
current epoch is an identity reset, not a rollback) — the feature changes
who writes the copy, never what a stale copy means.

## Related

- ADR 0030 d9 (baseline loss is an identity event; authenticated restore)
  + d16 as amended (the store anchor); ADR 0014 (root loss is re-pair —
  out of scope here).
- `docs/prds/gortyn/phase-1-transition-ceremony-runbook.md` §11 (the
  manual rule this replaces).
- [`0044-ceremony-app-export-lost-on-replay-import.md`](0044-ceremony-app-export-lost-on-replay-import.md)
  (the artifact-persistence precedent: `Documents/SignedArtifacts`).
