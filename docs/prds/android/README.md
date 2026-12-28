# PRD: the Android root app

> **Status:** PLANNED (design, 2026-11-09). The skeleton was written by the release-readiness
> T10 session (Opus 5.5, 2026-11-08) from the research note
> [`research-2026-11.md`](research-2026-11.md); the design session S0 (Fable 5.2) filled its
> open blocks on 2026-11-09 from the operator's rulings rr-android-build-1, rr-android-s0-1,
> rr-android-s0-2 and rr-android-s0-5.
> No app code exists yet; session S1's shared crate does ([S1, as built](#s1-as-built)). The
> research note stays as written: where it and this file differ, this file holds the decision.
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
`:1191-1236`): a Kotlin signer behind `sign(bytes) -> r||s (64)` / `publicKeyX963()` / a
self-attested custody class, StrongBox stamped as `KEY_PROVENANCE_STRONGBOX`, and a TEE key
never aliased to StrongBox. It is a root provisioning tool and nothing else, like the iOS app.

What the operator has ruled:

- **Minimum Android 11 (API 30)** (rr-t10-android-3).
- **StrongBox only for the first build; a TEE token gates the public Google Play release**
  (rr-android-build-1). The first build has no `tee` token. A phone without StrongBox gets a
  refusal that says why. On API 31 and later the app stamps from `KeyInfo.getSecurityLevel()`:
  `STRONGBOX` is token 2 and anything else is refused. On API 30 it requests StrongBox; a key
  that generates is StrongBox, and the `StrongBoxUnavailableException` path refuses (the
  `isInsideSecureHardware()` arm of rr-t10-android-3 is not used until the token exists). The
  verifier already accepts token 2, so the first build needs no seat update. Adding `tee` is
  owed item [`owed/release-readiness/t10/01`](../release-readiness/owed/t10/01-the-android-root-app-stamps-strongbox-only-until-a-tee-token-exists.md).
- **The binding is hand-written JNI glue** through the `jni` crate, in the FFI shim's own
  workspace. The shim moves from `ios/mesh-cert-ffi` to a platform-neutral folder shared by
  both apps, after the release-readiness W3 ceremony; the session plan puts the move before
  any Android binding code. The
  shim marshals only.
- **The ceremony logic is a shared Rust crate** (rr-android-s0-1, Q1). The byzantion/phase-1
  line "Only the signature itself is platform code" no longer describes the iOS app as built: on
  `release-readiness/beta-2` at `e6424210` it holds 4,648 lines of ceremony logic in Swift
  outside any UI file (the strict request decoder, the engine's epoch and replay rules, both
  diffs, the baseline and its anchor guard, identity allocation, the approval copy). Android
  does not port those to Kotlin. A new crate in the main workspace, covered by the gate, holds
  the decoder, the baseline rules, the preflight refusals, both diffs, the rendered rows and a
  staged signing plan (signing bytes out, signatures in, no callback). Kotlin keeps the signer,
  storage, file intake and layout. The iOS app is not moved onto the crate by this plan; that
  is a separate, later decision. The crate's first PR merges after W3.
- **A time-window key, for now** (rr-android-s0-1, Q2). One
  approval signs a cert for every member, the snapshot and, when the grant set is replaced,
  each grant record and the set: 20 signatures for 10 members and 8 grants. A per-use key
  would show 20 system prompts. The first build's key is authorized for a few seconds after
  one prompt, accepts a strong biometric or the device credential, and prompts again if the
  window lapses mid-batch. The window's length is derived from signing times measured on the
  test device. **The question returns to the operator** when two device tests have results:
  whether a plain screen unlock opens the window (then the key needs no prompt for that long
  after any unlock, and the approval prompt is enforced by the app, not the key), and whether
  the hardware enforces the window. Nothing is frozen before the public release: test roots
  are throwaway, and a key's authentication parameters are fixed for that key's life.
- **The first build has no subscription and no network permission** (rr-android-s0-1, Q3).
  It is the ceremony tool only. The relay subscription is a later session.
- **A destroyed key means a new root and re-pairing** (rr-android-build-1, R1), with a warning
  when the key is created and in the app's standing text. A recovery mechanism comes later;
  ADR 0014 §2 and `future/0035` reserve seed escrow, and nothing here designs it.
- **Play Store distribution of an AGPL-3.0-only app** is open and is counsel's; it is part of
  the one legal review before public launch. It does not block building.

### Warrant

- **A `tee` custody token, its verifier arm, a third `ExternalKeyCustody` variant:** not in
  this plan's first build. Owed `t10/01` carries it and answers these questions in its own
  plan. The cheapest alternative (StrongBox only, an honest refusal elsewhere) is what the
  first build does.
- **The binding:** the `jni` crate is a new dependency of the FFI shim's workspace (0.x,
  MIT/Apache-2.0; already in the main workspace's lockfile transitively). No permanent
  mechanism: the JNI functions version with the app. The shim's move edits one line of
  CLAUDE.md's `unsafe` allow-list and the external-signer bullet in
  `docs/architecture/invariants.md`; that wording is the operator's.
- **The shared ceremony crate:** no permanent mechanism. It adds no wire tag, format, audit
  kind or config key, and can be removed with its callers.
- **A Google Play purchase rail in the entitlement service:** not in the first build. It is an
  append-only string and so permanent; the subscription session answers these questions
  before designing it.

**Warrant:** sessions S1 to S7 add no permanent mechanism. The two candidates that would
(`tee`, the purchase rail) are deferred to sessions that answer the questions first.

### Data inventory

The first build transmits nothing: it holds no network permission.

| Stream | What's in it | Where it flows | Where it's stored | Retention (how long; what ends it) |
|---|---|---|---|---|
| Ceremony request in | A JSON file: member keys, relay names and URLs, grant records | From a file the person picks in the system file picker (no permission) into the app | Memory only | Until the ceremony completes, another request is imported, or the app closes |
| Signed artifacts out (root public key, snapshot, grant set) | Public material: a public key and signed, self-authenticating files | Out only when the person uses the share sheet | App-private storage, one folder per signed epoch | Until the app is uninstalled or its storage is cleared |
| The phone's own record (baseline) | Last-signed epoch and grant sequence, membership, local names, retired identities, grant inventory, the root public key | Nowhere | App-private storage, excluded from backup and device transfer | Until the app is uninstalled or its storage is cleared |
| Subscription: purchase token, verified with the Play Developer API | Does not exist in the first build | n/a | n/a | The subscription session's plan fills this row before the stream exists |
| Subscription: Play's purchase notifications | Does not exist in the first build | n/a | n/a | As above |
| Entitlement client calls (nonce, subscribe) | Does not exist in the first build | n/a | n/a | As above |
| Android vitals (crash and ANR data) to Google | Does not exist in the first build: it is not distributed through Google Play | n/a | n/a | The Play release session's plan fills this row, with Google's stated period, before the stream exists |
| Play Integrity calls | Does not exist: Play Integrity is not adopted | n/a | n/a | A plan that adopted it would fill this row before the stream exists |

Constraints already set, for the sessions that add the later rows: no accounts (so Play's
in-app account-deletion requirement does not apply; say so in the Data safety form); the Play
purchase's account-identifier field stays unset, as `appAccountToken` does on iOS; the Data
safety answers match the published privacy page; Google is listed as a processor for
distribution, billing and Android vitals.

### Custody table

| Step | Where it lives | Form (plaintext / encrypted / hardware-held / split) | Who can reach it |
|---|---|---|---|
| Generation | Inside the phone's StrongBox chip. Refused when the phone has no StrongBox or no screen lock | Hardware-held, non-exportable | Nobody can read it; only this app can ask for a signature |
| Use (each signing batch) | StrongBox signs after the person authenticates with a strong biometric or the device credential (the time-window key above) | Hardware-held | This app, with the person present. Open until the device tests report: whether a recent screen unlock alone satisfies the key |
| Public key export | App-private storage; the QR code; the share sheet | Plaintext, public | Anyone the person shares it with |
| Backup / migration | None. The key cannot leave the chip, and the app's data is excluded from backup and device transfer | n/a | Nobody |
| Invalidation | The screen lock is removed or forcibly reset; the app is uninstalled or its storage cleared (**unverified** until the device test); a factory reset | Destroyed | n/a |
| Recovery | None (R1): a new root on this or another phone, and every machine paired again | n/a | The person |

Enrolling a new fingerprint should not invalidate this key: Android's reference applies
enrolment invalidation only to a key with no positive validity duration
(`KeyGenParameterSpec.Builder.setInvalidatedByBiometricEnrollment`, retrieved 2026-11-09), and
this key has a window. Device test 2 checks it.

**How a destroyed key is detected.** When the key is created the app records the root public
key in its private storage. At launch and before every signing batch it checks, in order, that
the phone still has a secure lock (`KeyguardManager.isDeviceSecure()`), that the Keystore
alias exists, and that starting a signature does not throw
`KeyPermanentlyInvalidatedException`. A recorded public key with any check failing is the
destroyed state: the app says so in a red state on its main screen, disables import and
signing, and keeps the already-signed files shareable. Uninstalling or clearing storage is
expected to remove the key (**unverified** until device test 3) and removes the record with
it, so that case would show as a fresh install, which is why the warning names it in advance.

**The recovery path's screens.** The red state has one action, creating a new root, which
shows the creation warning again. The new root keeps this phone's counters: they never go
backwards, as the iOS app never overwrites a baseline when it creates a root. The next ceremony
is the re-pair. The destroyed root's public key stays visible as the previous root.

#### Warning and loss text

Approved by the operator (rr-android-s0-1, Q4, 2026-11-09). The app shows these strings exactly;
a change to any of them goes back to the operator. The claim that uninstalling the app or
clearing its storage destroys the key is **unverified** until device test 3; the text does not
ship before that test confirms it.

**At key creation (a dialog before the key is generated):**
> **Your screen lock protects this key**
> This phone is about to create your mesh's root key. The key works only while this phone has
> a screen lock. If you remove the screen lock, uninstall this app or clear its storage,
> Android destroys the key. It can't be restored or backed up. You would have to create a new
> root and pair every machine again.
> [Cancel] [Create root key]

**Standing text (main screen footer, where iOS has its team-move line):**
> Removing this phone's screen lock, uninstalling this app or clearing its storage destroys
> the root key. There is no backup: you would create a new root and pair every machine again.

**No StrongBox (the A′ refusal):**
> **This phone can't hold a root key yet**
> LLM Root keeps the root key in a StrongBox security chip, and this phone doesn't have one.
> Support for more phones is planned.

**No screen lock at creation:**
> **Set a screen lock first**
> The root key is protected by this phone's screen lock. Set a PIN, pattern or password in
> Settings, then come back.

**Key destroyed (the Root section turns red; import and signing are disabled; signed files
stay shareable):**
> **Root key destroyed**
> Android destroyed this phone's root key. This happens when the screen lock is removed. The
> key can't be restored.
> Details: To keep using your mesh, create a new root on this phone, then pair every machine
> with it again. Files you signed before are still listed below. Previous root: `<16 hex>…`
> [Create a new root]

### Approval surface

| Question | Answer |
|---|---|
| What exactly does the approver see? | The same rows as the iOS app, in the same order: the baseline's state, the membership diff (new, removed, key-changed, capability-key rows, the unchanged count), the relay rows, the grant plane (set-level rows, then revoked, reissued, added and changed cards), and the Approve button whose title carries the counts. Every row is a `{label, value, emphasis}` triple from the shared crate; the render fixture pins them |
| Can a compromised composer change what is signed without changing what the approver sees? | No. The rows and the signing bytes are both computed by the shared crate from the same decoded request and the phone's own baseline; the identities the approver sees are allocated on the phone at import and bound at signing. The composer supplies the request and nothing else |
| Is it a diff or an inventory? | A diff against the phone's own record of what it last signed |
| Where does human-readable naming come from? | Local names held on the phone, never signed and never taken from the wire; a request's proposed name is shown as an editable suggestion |

Two renderers must not disagree on what a person approves. The fixture
`crates/proxenos-grants/tests/vectors/grant-approval-render-v1.json` and the confirmation-words
fixture `crates/proxenos-mesh-cert/tests/vectors/confirmation-words-v1.json` are the contract.
Before the Android screen exists the render fixture grows to cover the text it does not pin
today: the section headers, the Approve title with its counts, the rebuilt banner, the
membership and relay rows, and the baseline health copy. The iOS test judges the extension
first, then the shared crate. Some of that text is inline in the iOS app's `ContentView.swift`
and must be pulled into testable functions: an edit to the iOS approval screen's code that
changes no text and ships with a later iOS build.

Dates and durations are fixed-UTC, locale-independent text produced by the shared crate, never
by the device locale.

### Disclosure

**Disclosure:** this plan changes nothing a user sees. The first build lands with a changelog
fragment and this file's as-built section; the website's /privacy/ and /terms/ gain their
Android rows once Android code exists (session S10); the Play listing and the Data safety form
are part of the Play release session (S11).

### Evidence

**Evidence:** one record for the first build, collected only on a head CI has accepted:
clause 1 (real hardware) for the device tests below, and clause 2 for the signing-time
measurement the window's length is derived from. The gate and the new `android` CI lane
express every other claim.

Device tests, on the operator's Pixel 9a unless stated:

1. The screen lock is removed: the key is destroyed, detected, and the red state is shown.
2. A fingerprint is enrolled: the key survives.
3. The app's storage is cleared, and the app is uninstalled and reinstalled: the key is gone.
4. Key generation and signing with a PIN and no Class 3 biometric enrolled.
5. A 20-signature batch: the prompts shown, the wall time, and the window lapsing mid-batch.
6. Whether a plain screen unlock opens the window, and whether the hardware enforces it
   (`KeyInfo.isUserAuthenticationRequirementEnforcedBySecureHardware()`). These two results go
   back to the operator.
7. The built `.so`'s LOAD segments are aligned to 16 KB (also a CI check).
8. The API 30 stamping path, on an Android 11 emulator image. An emulator has no StrongBox, so
   this exercises the refusal arm only. The arm where an API 30 phone has StrongBox needs such
   a phone; none is on hand, so a unit test over a faked Keystore covers it and the record
   states that as a residual.
9. End to end: a ceremony signed on the phone whose snapshot a proxd seat verifies and
   installs, on a throwaway mesh.

A measurement that corrects a fact this file or the research note states closes with a
classified `scripts/prose-grep.sh` sweep.

## Alternatives considered

- **A Kotlin port of the ceremony logic.** It needs no new Rust. It lost because it is a
  second hand-kept copy of the app's most security-critical code in a language the gate does
  not reach, every later request-format change would land twice, and Kotlin and Swift could
  only be compared through fixture files. Reopen it if the Android app is to stay permanently
  small and the iOS app is never to share code.
- **A per-use key** (one system prompt per signature). It ties each signature to one
  authentication. It lost for now because a run of 20 prompts trains a person to stop reading.
  The device tests may reopen it.
- **`tee` from the first build.** It lost to StrongBox-first because accepting `tee` is the
  one-way step, and the first build's phones are the operator's test devices.
- **UniFFI or JNA for the binding** (research note, section 3). The staged signing plan needs
  no callback, which is UniFFI's advantage.
- **The subscription in the first build,** or a companion app for it so the signer never holds
  `INTERNET`. The first build simply has neither.
- **Play Integrity device recall** as the free tier's per-device record: design input for
  that track, not this app (research note, section 2).

## Risks

- **The first build refuses most phones.** DroidCCT (arXiv 2601.11745 §IV-A, retrieved
  2026-11-09; data from 2024-03-05 to 2024-05-06) found StrongBox on 8.7% of premium-tier,
  7.2% of medium-tier and 0.2% of low-tier devices, with tiers by RAM and no sample size
  stated for that section; of devices without StrongBox, 92.7% to 99.2% have a TEE. That is
  why `t10/01` gates the public release.
- **A time-window key may be weaker than it looks.** If a screen unlock opens the window, the
  key enforces only "the phone was unlocked seconds ago". Device test 6 measures it and the
  operator rules again.
- **Silent root loss.** Removing the screen lock destroys the root, and uninstalling the app
  or clearing its storage is expected to (**unverified** until device test 3). The warning,
  the detection and the recovery path above bound it; nothing restores the key.
- **A build signed with a different key cannot update in place.** Android replaces an app
  only with a build signed by the same app signing key; otherwise the old app is uninstalled
  first, and the root key is expected to go with it (device test 3). Debug, sideloaded and
  Google Play builds often
  differ in that key, so a root made on a sideloaded build is throwaway and may not carry
  over to the Play build (accepted: operator ruling rr-android-s0-2). The app signing key,
  including whether Google Play holds it, is decided in the Play release session (S11)
  before any root meant to be kept.
- **Two engines until iOS moves.** The Swift app and the shared crate can disagree. The
  Swift-emitted ceremony vectors (S3) bind them; before S3 the crate is proven only against
  the existing fixtures.
- **API churn** (research note): Protected Confirmation's status, the attestation roots, Play
  Integrity's beta features, and the 16 KB page deadline of 2027-02-01. None is load-bearing.
- **Rollback.** Every session lands as its own PR and can be reverted alone. S1 adds a crate
  nothing calls; S2 moves files and the paths that name them; S3 changes iOS code but no text
  a person reads; the Android app is not distributed before the public release gate.

## First milestones

1. **The shared crate, pure part.** It decodes every committed composer fixture, refuses what
   the Swift decoder's tests refuse, and reproduces the render fixture's rows.
2. **The shim moved** to its platform-neutral folder with every lane green and no closed
   record edited.
3. **The fixture extension and the ceremony vectors,** judged green by the iOS test and then
   by the crate.
4. **The signing plan and the JNI entry points:** a software signer drives a full ceremony in
   a Rust test; the DER to r‖s vector passes; the Android `.so` builds with 16 KB alignment.
5. **The signer on a device:** device tests 1 to 8 recorded.
6. **A ceremony signed on the device,** import to export, with the egress check green: the
   built APK holds no network permission.
7. **The close:** a seat verifies and installs a snapshot the phone signed (device test 9),
   and the evidence record is collected on an accepted head.

### Session plan

Each session lands its own PR, in order, with no stacked PRs. The PRs go into `main`, with one
exception (operator ruling rr-android-s0-5). S3 is based on `release-readiness/beta-2`, where
the iOS app as built lives. That branch takes `main` at least weekly, which brings S1's crate
to it, but nothing goes the other way before the branch itself merges into `main`, and that
merge has no date. So S3 ends with one small PR into `main` that carries only its fixture and
vector files and the Rust tests that read them; the Swift edit reaches `main` with the branch.
S2's move lands on `main`. One script that exists only on `release-readiness/beta-2`,
`ios/tools/archive.sh`, names the shim's path in two lines and is corrected there with the
next sync or right after it. A session that pushes
a branch another session will continue opens its PR as a draft at the first push. An evidence
record is collected only after every lane is green on the head it pins. No session starts a
background loop without a stated end. Each session's kickoff is written by this design session
and amended by the session before it.

| Session | Goal | Starts | Why the cut is here |
|---|---|---|---|
| S1 | The shared ceremony crate, pure part: decoder, baseline rules, preflight, diffs, rows | Now; its PR merges after W3 | It touches neither iOS nor the shim, so it does not wait for W3 |
| S2 | The shim's move to a platform-neutral folder, on `main`; `ios/tools/archive.sh` on `release-readiness/beta-2` corrected with the next sync | After W3 | The move touches the iOS build and CI paths; it is mechanical and reviewed alone |
| S3 | The render fixture grown, and Swift-emitted ceremony vectors; iOS judges first, then the crate. On `release-readiness/beta-2`, then one PR carrying the fixture, the vectors and their Rust tests to `main` | After W3 and S1 | It edits the iOS app's approval-screen code, so it is reviewed alone |
| S4 | The staged signing plan and the JNI entry points; the DER to r‖s vector; the Android library build | After S2 and S3's PR into `main` | The first `unsafe` for Android; its own review |
| S5 | The Android project: the StrongBox signer, the warning, detection and recovery screens, the `android` CI lane; device tests 1 to 8 | After S4 | The first session that needs the device; its results return Q2 to the operator |
| S6 | The approval screen, a ceremony signed on the device from import to export, the egress check | After S5 | The approval surface is reviewed against the fixture, apart from custody |
| S7 | The first build's close: device test 9, the evidence record, this file's as-built | After S6, on a green head | The record pins an accepted head |
| S8 | Owed `t10/01`: the `tee` token | Before the public Play release | Normative text and a fleet update; its own plan |
| S9 | The relay subscription on Android | Before the public Play release, once the Play organization account exists | Permanent mechanism (the purchase rail) with its own Warrant |
| S10 | The website's Android rows on /privacy/ and /terms/ | After S6 | Nothing Android goes on the pages before code exists |
| S11 | Play release preparation: the listing, the Data safety form, the legal review's outcome | After S8 to S10 | Hands-on steps at the Play console |

### S1, as built

The shared ceremony crate's pure part is `crates/proxenos-root-ceremony` (2026-12-16; ruling
rr-android-s1-plan-1). It holds the decoder, the baseline and its anchor, preflight, recovery,
both diffs and the approval rows. No shipped code calls it yet (the app composer's property
test does), and the iOS app is unchanged. Its public items and every measured difference from
iOS are in its
[README](../../../crates/proxenos-root-ceremony/README.md). The W3 ceremony its PR waited for
ran on 2026-11-13 and 14.

### Handoff from S1 to S3

**Restate S3's base first.** The session plan bases S3 on `release-readiness/beta-2`. That
branch merged into `main` on 2026-12-09 (#759) and is gone from origin, so the Swift app and
the crate are both on `main`.

**Re-port the approval text before any app uses the crate.** The crate's rows are the iOS
approval screen's text at `f69999aa`. The review rework owed as
[`owed/release-readiness/t9/50`](../release-readiness/owed/t9/50-the-approval-screens-information-density.md)
changes that text: each row gets a shorter text, some of it reworded, with the full
explanation behind a disclosure. The crate was not changed for it, so once that rework is on
`main`, S3 re-ports the rows and the full explanations, and repeats the search behind the
"Screen text no iOS test states" list below.

**Port the key history and the lookup that reads it.** Since #1120 the iOS record keeps
`keyHistory`, and `MembershipDiff.compute` names the last holder of every new or changed
endpoint and capability key. The crate drops the history on a write. S3 adds the field under
the same stored names, ports that one lookup in place of `endpoint_readd`, with its words and
its caution, adds the refusal of one member's endpoint as another's capability key, and adds a
record written by Swift that holds a history.

**Refusals no iOS test reaches** (read from the test sources at `f69999aa`). Each is a
candidate for a Swift-emitted vector:

- `bindingSetTooLarge` and `tooManyBindingRows`: no iOS test names either.
- `malformedBinding`, for these reasons: a set member that is empty or over the length
  ceiling, or that carries a refused scalar; a binding's device uuid that is not canonical; an
  empty, oversized or unrenderable provider or endpoint host; and userauth dimensions on a
  grant whose kinds do not cover userauth.
- `badEndpointHost`, for a scheme, userinfo, bracket or whitespace character.
- `badGrantID`, for an empty id, one over 128 bytes, a hyphen at either end, or a doubled
  hyphen.
- The number, `null`, syntax and encoding cases in the crate README's decode table, which also
  says which were measured and which were read from source.

`unreadable` (no read access to the file) is raised by the iOS view, not the decoder. The crate
does no I/O and has no such refusal; the Android app supplies it.

**Screen text no iOS test states** (every string in `ApprovalRows.swift` and
`MembershipRows.swift`, and the `GrantDiff.swift` strings they show, searched for in the test
sources at `f69999aa`):

- Members: "Membership and relay ceiling unchanged — a re-mint refreshing validity windows.",
  "N unchanged", the "Re-enrollment of …" heading, the petname field's placeholder, the
  petname-collision line, the row titles "… — capability key added" and "… — capability key
  changed" with their key fragments, and the "was:" and "now:" prefixes of the key-binding
  words.
- Relays: "Relay de-authorized — …" and the banner "LAN-only — no relays authorized by this
  ceremony".
- Grants: the rebuilt-inventory banner, the revoke-everything text, the "Added by this
  ceremony" and "Changed by this ceremony" headers, the "field: old → new" lines, and "N
  grants unchanged".

`MembershipRowSnapshots` types "Relay authorized — …", "Relay changed — …" and "Will enroll as
…" itself instead of reading them from the app, so it would not catch a change to them either.
`ApprovalScreenGlyphs` checks only that no glyph is added and no text is cut. The render fixture
holds none of these strings.

**Where the two apps differ on purpose,** each with an owed item that changes iOS:

- A key named twice in one object: the crate refuses the file, iOS takes the first value
  ([`owed/release-readiness/t10/02`](../release-readiness/owed/t10/02-the-ios-root-app-takes-the-first-of-a-repeated-json-key.md)).
- A binding over mint's 4096-byte ceiling: the crate refuses it at import, iOS shows the card
  and fails at signing
  ([`owed/release-readiness/t10/03`](../release-readiness/owed/t10/03-the-ios-root-app-shows-a-grant-whose-binding-mint-will-refuse.md)).

S3 also decides whether iOS prints its two unchanged counts as plain digits, as the crate does;
iOS groups them by locale, so they differ from 1,000.

### Handoff from S1 to S4

**Refuse a last-signed number of `u64::MAX`, at import and at signing.** Four functions of the
crate compute last-signed + 1 with a plain addition, as the Swift does: `preflight`, its
grant-refusal step, `GrantDiff::compute` and `BaselineHealth::line`. At `u64::MAX` that panics in
a debug build and wraps to 0 in a release build, where preflight still refuses but the text is
wrong. This was traced in the source, not measured. The number comes from the phone's record, its
anchor or a person typing it in recovery, never from a request file. S4 refuses it where it
enters, before it calls any of the four, and uses a checked addition where it signs, never a
saturating one. `ScreenInput.pending_epoch` is the caller's own addition and takes the same
check. Both refusals are in words the operator approves. The iOS app has the same gap (owed
`release-readiness/t10/04`).

**Port the rule for loading the stored baseline.** iOS's `KeychainBaselineStore.decodeGuarded`
is pure, and the crate holds only its pieces (`baseline_from_json`, `anchor_from_json`,
`BaselineAnchor::regression`). The rule: an unreadable baseline goes to the loss path; a
readable one that regresses against its anchor is an identity event, never loss; an unreadable
anchor does not block the baseline. S4 ports it with the door that takes the stored bytes, with
the texts of `BaselineStoreError`'s `corrupt` and `regressed`, and with the iOS test
`loadPathRoutesCorruptAndRegressedDistinctly`.

**`sign` refuses in its own order.** The crate's `preflight` follows iOS's `preflight`, which
lists the grant refusals last. iOS's `sign` checks the grant-sequence floor before the
`existing` members, so S4 takes the order from `sign`.
