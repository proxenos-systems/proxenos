# owed/release-readiness/t10/01 — The Android root app stamps StrongBox only until a `tee` token exists

> **Status:** Owed
> **Kind:** deferred-feature
> **Owed-because:** later-phase
> **Blocking:** **Gate: the public Google Play release of the Android root app** (operator ruling
> rr-android-build-1, 2026-11-09): the app is not released publicly on Google Play until a
> TEE-held root key has its own custody token and every seat accepts it. Building the app, and
> testing it on phones that have StrongBox, are not gated.
> **Filed:** 2026-11-09 — the Android root app's design session (the builder session named
> rr-android-s0, which is a session name and not a ruling id; the gate is operator ruling
> rr-android-build-1); number assigned by proxenos-cf

## The gap

The first Android build holds the root key in StrongBox only. A phone without StrongBox gets a
refusal that says why. No custody token exists for a key held in the TEE, and the verifier
rejects an unknown token under every policy
(`docs/architecture/invariants.md` §"Mesh coordinator & device identity" ⑥;
`crates/proxenos-mesh-cert/src/lib.rs`,
the `key_provenance` match in the cert verifier), so the app cannot honestly root a mesh on
such a phone today.

## Its bounds

Most Android phones have no StrongBox. The best figure found is DroidCCT (arXiv 2601.11745
§IV-A, retrieved 2026-11-09; data gathered 2024-03-05 to 2024-05-06): StrongBox on 8.7% of
premium-tier, 7.2% of medium-tier and 0.2% of low-tier devices, where tiers are by RAM and
§IV-A does not state its sample size. Of the devices without StrongBox, 97.1%, 99.2% and 92.7%
(premium, medium, low) have a TEE. So the first build refuses more than nine phones in ten in every tier, which is why
this item gates the public release and not the build.

Nothing fielded changes meaning when the token is added: ADR 0016 ⑥ makes the token list
append-only, and `future/0038` already records the intended posture (the signer requests
StrongBox first and stamps what it got; `Production` accepts `tee`). Accepting `tee` is the
one-way part: once TEE-rooted certs are fielded, tightening means re-pairing.

## What a later change must do

1. Answer the plan template's Warrant questions for the token (permanent, append-only).
2. Append the `tee` custody token, its verifier arm, and a third `ExternalKeyCustody` variant
   with its own FFI entry point (custody stays closed structurally at the ABI).
3. Put the invariants.md wording to the operator: the token list in §"Mesh coordinator &
   device identity" ⑥ and the external-signer bullet that names `se`/`strongbox`. That text is
   normative.
4. Update every seat's proxd to a build with the arm BEFORE any TEE-rooted cert can reach it.
5. In the app: on API 31 and later map `getSecurityLevel()` `TRUSTED_ENVIRONMENT` to the new
   token; on API 30 restore the `isInsideSecureHardware()` arm that operator ruling
   rr-t10-android-3 describes and the first build refuses. Never stamp a TEE key as StrongBox.
6. Test the TEE path on a real device (the Pixel 9a has both a TEE and StrongBox; generating
   without the StrongBox request exercises it).
