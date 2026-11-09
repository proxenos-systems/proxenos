# PRD: the Android root app (skeleton)

> **Status:** PLANNED (skeleton, 2026-11-08). Written by the release-readiness T10 session
> (Opus 5.5) from the research note [`research-2026-11.md`](research-2026-11.md). The blocks
> below are titled and left open where the Android build has not answered them yet; the build's
> plan fills them before any code (`docs/plan-template.md`).
> **Track name:** open. Generation codenames are the operator's (`docs/naming.md`); this
> directory is named for the platform until one is chosen.
> **Origin:** the release-readiness PRD's T10 entry
> ([`../release-readiness/README.md`](../release-readiness/README.md) §T10); not gating.

## Decision

An Android twin of the iOS root app: a phone that holds the mesh's root key in Android
Keystore, renders a ceremony request's diff, and signs it after a person approves. Its Google
Play name is **LLM Root**, app ID `systems.proxenos.Root`; it is not offered in EU storefronts;
its content rating is 18+.

It inherits the byzantion/phase-1 Android decision
([`../byzantion/phase-1-mesh-transport.md`](../byzantion/phase-1-mesh-transport.md)
`:1191-1236`): one provisioning core in `proxenos-mesh-cert`, a Kotlin signer behind
`sign(bytes) -> r||s (64)` / `publicKeyX963()` / a self-attested custody class, StrongBox
stamped as `KEY_PROVENANCE_STRONGBOX`, and a TEE key never aliased to StrongBox. It is a root
provisioning tool and nothing else, like the iOS app.

Open decisions (the research note's "Decisions for the operator"):
- **StrongBox only, or the TEE too** (OPERATOR; permanent if a `KEY_PROVENANCE_TEE` token is
  added); either way the minimum is API 30 (Android 11): stamping reads
  `KeyInfo.getSecurityLevel()` from API 31, and on API 30 the StrongBox request's outcome plus
  `isInsideSecureHardware()` (research note, section 1)).
- **The binding, and where its `unsafe` lives** (OPERATOR; the allow-list in CLAUDE.md is a
  project rule).
- **Play Store distribution of an AGPL-3.0-only app:** open (OPERATOR).

### Warrant

_Open._ Candidates for permanent mechanism, each to be answered before its design:
- a `KEY_PROVENANCE_TEE` const and verifier arm, plus a third `ExternalKeyCustody` variant;
  cheapest alternative: StrongBox only, refusing honestly elsewhere;
- a binding toolchain (UniFFI or JNA) or a new `unsafe` crate; cheapest alternative: JNI glue
  inside the existing quarantined FFI workspace;
- a new append-only purchase-rail string for Google Play in the entitlement service; cheapest
  alternative: none if the app sells the subscription, since the rail names the store.

### Data inventory

_Open; required (the app transmits data)._ Known streams to cover, from the iOS twin and the
company website's app-release privacy brief (the Google Play section):

| Stream | What's in it | Where it flows | Where it's stored | Retention (how long; what ends it) |
|---|---|---|---|---|
| Ceremony request in | | | | |
| Signed artifacts out (root public key, snapshot, grant set) | | | | |
| Subscription: purchase token, verified with the Play Developer API | | | | |
| Subscription: Play's purchase notifications | | | | |
| Entitlement client calls (nonce, subscribe) | | | | |
| Android vitals (crash and ANR data) to Google | | | | |
| Play Integrity calls, only if ever adopted | | | | |

Constraints already set: no accounts (so Play's in-app account-deletion requirement does not
apply; say so in the Data safety form); the Play purchase's account-identifier field stays unset,
as `appAccountToken` does on iOS; the Data safety answers match the published privacy page; Google
is listed as a processor for distribution, billing and Android vitals.

### Custody table

_Open; required (the app holds the root key)._

| Step | Where it lives | Form (plaintext / encrypted / hardware-held / split) | Who can reach it |
|---|---|---|---|
| Generation (per-use key; may need an enrolled strong biometric, a device test) | | | |
| Use (each signature, behind user authentication) | | | |
| Public key export | | | |
| Backup / migration | | | |
| Invalidation (lock screen removed; a new biometric enrolled, for a biometric-only key) | destroyed | | |
| Recovery | | | |

Known before the build: an auth-bound key is irreversibly invalidated when the screen lock is
removed, and a biometric-only key when a biometric is enrolled (research note, section 1 and the
risk "Silent root loss"). For a root key that is root loss, so re-root and re-pair (ADR 0014).
**Required before code:** the warning the app gives (at key creation and in its standing text),
how it detects and reports an invalidated key, and the recovery path.

### Approval surface

_Open; required (the app is the human approval surface for a signed format)._ Inputs already
known: the render fixture `crates/proxenos-grants/tests/vectors/grant-approval-render-v1.json`
and the confirmation-words fixture `crates/proxenos-mesh-cert/tests/vectors/confirmation-words-v1.json` are
the conformance contract for the Android renderer, and the fixture must first grow to cover the
section headers, the Approve button title with its counts, and the membership and relay rows
(research note, section 4). Still open: whether per-use key authentication means one prompt per
signature in a batch, and what the approver sees on each.

| Question | Answer |
|---|---|
| What exactly does the approver see? | |
| Can a compromised composer change what is signed without changing what the approver sees? | |
| Is it a diff or an inventory? | |
| Where does human-readable naming come from? | |

### Disclosure

_Open._ The app's store listing, the privacy page's Android rows and the Data safety form; the
website pages update as one of the build's deliverables.

### Evidence

_Open._ Real-device claims (StrongBox and TEE key generation, per-use authentication, the 16 KB
`.so` alignment) are ones CI cannot make (plan-template §Evidence, clause 1).

## Alternatives considered

From the research note: StrongBox-only custody; UniFFI or JNA for the binding; a companion app
for the subscription so the signer holds no `INTERNET` permission; Play Integrity device recall
as the free tier's per-device record.

## Risks

From the research note: Keystore API churn (Protected Confirmation, attestation roots, Play
Integrity beta features, the 16 KB page deadline of 2027-02-01); phones without StrongBox; batch
approval UX under per-use keys; silent root loss when the screen lock is removed (see the custody
table).

## First milestones

_Open._ Candidates: the Kotlin signer with a DER→r‖s conversion vector; the render fixture
extension, judged by the iOS test first; the bounded-egress check ported (permission allowlist on
the built APK, network-symbol grep, signing files byte-diffed).

### Session plan

_Open; required once the work spans more than one session._
