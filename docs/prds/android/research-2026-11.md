# Android root app: research note (release-readiness T10)

> **Status:** research, 2026-11-08. Written by the release-readiness T10 session (Opus 5.5)
> for the Android PRD ([`README.md`](README.md)). It recommends and decides nothing: every
> decision below is the operator's, and the ones marked **OPERATOR** would add permanent
> mechanism if adopted.
> **Sources:** every platform fact carries its source; all web sources were retrieved
> 2026-11-08, and a claim no primary source settled says **unverified**. Nobody ran anything on
> Android hardware for this note, so nothing here is measured. Repo citations name their branch:
> `main` at `31b46fe3` unless marked `beta-2:` (`release-readiness/beta-2` at `56afc518`, where
> the iOS app as built lives).
> **Scope:** the five topics of the release-readiness PRD's T10 entry
> ([`../release-readiness/README.md`](../release-readiness/README.md) §T10): Keystore as the
> root, Play Integrity device recall, the binding, a single-screen Compose twin, and the
> bounded-egress tripwire.

## What is already decided

The Android direction was ratified in byzantion/phase-1 (2026-07-04;
[`../byzantion/phase-1-mesh-transport.md`](../byzantion/phase-1-mesh-transport.md) `:1191-1236`),
and this note works inside it:

- **One provisioning core.** Payload construction, stamping, assembly and verification stay in
  `proxenos-mesh-cert`; only the signature is platform code, behind `sign(bytes) -> r||s (64)`,
  `publicKeyX963()` and a self-attested custody class. The iOS side already names "a Kotlin
  interface later" (beta-2:`ios/ProxenosRoot/ProxenosRoot/RootSigner.swift:6-23`).
- **Custody tokens.** StrongBox maps to the existing `KEY_PROVENANCE_STRONGBOX = 2`
  (`crates/proxenos-mesh-cert/src/lib.rs:826`). A TEE-held key has no token today and is never
  aliased to StrongBox ([ADR 0016](../../decisions/0016-cert-format-multi-authority-reservations.md)
  ⑥, token-list note). `future/0038` already records the intended posture: the signer requests
  StrongBox first and stamps what it actually got, and `Production` accepts `tee`
  ([`../../future/0038-org-key-authority-and-keystore-backends.md`](../../future/0038-org-key-authority-and-keystore-backends.md)
  `:36-62`). Assigning the token waits for the Android signer milestone.
- **The FFI.** A hand-written C ABI, bytes in and bytes out, no callbacks, in its own Cargo
  workspace at `ios/mesh-cert-ffi/` (`Cargo.toml:16` empty `[workspace]`; `:27`
  `crate-type = ["staticlib", "lib"]`; 11 `pub unsafe extern "C"` functions in `src/lib.rs`).
  UniFFI was declined, with a recorded trigger to reconsider it: "the Android app starts, or the
  FFI surface outgrows the provisioning primitives" (byzantion/phase-1 `:1235-1236`). This note is that
  reconsideration (Decision 3).
- **Licensing.** Mobile apps ship AGPL-3.0-only; attested-build gating (Play Integrity, key
  attestation) may be required for the managed mesh tier only, and the sovereign tier pairs any
  client by design (`docs/architecture/invariants.md:4285-4301`;
  `docs/architecture/licensing-and-contribution.md:172-201`). Nothing in this note proposes
  narrowing that.

## 1. Keystore as the root

**StrongBox is optional hardware.** StrongBox is a KeyMint implementation in a secure element
with its own CPU, storage, RNG and timer, available from API 28; Google calls it "slower, more
resource-constrained" and says "for most apps, StrongBox is not necessary"
([Keystore](https://developer.android.com/privacy-and-security/keystore)). The Android 16 CDD
§9.11.2 says device implementations with a dedicated secure processor "are STRONGLY RECOMMENDED
to support StrongBox. StrongBox will likely become a requirement in a future release" (C-SR-1),
and a device that has it declares `FEATURE_STRONGBOX_KEYSTORE`
([Android 16 CDD](https://source.android.com/docs/compatibility/16/android-16-cdd)). What the
CDD does require (§9.11, C-1-1) is that a device supporting a secure lock screen backs its
keystore "with an isolated execution environment", that is, a TEE. StrongBox KeyMint must
support P-256 with SHA-256 and has no curve-25519 support
([IKeyMintDevice.aidl](https://android.googlesource.com/platform/hardware/interfaces/+/refs/heads/main/security/keymint/aidl/android/hardware/security/keymint/IKeyMintDevice.aidl)),
which is consistent with ADR 0011's P-256 choice. Pixel phones have had StrongBox since the
Pixel 3's Titan M
([Android Developers Blog, 2018-10](https://android-developers.googleblog.com/2018/10/building-titan-better-security-through.html)).
**No official figure** for the share of phones with StrongBox was found; the assumption that
many mid-range phones lack it is an inference, not data.

**There is no automatic fallback.** `setIsStrongBoxBacked(true)` on hardware that cannot serve
the request throws `StrongBoxUnavailableException`; the Keystore page's advice is to "generate or
import the key without calling `setIsStrongBoxBacked(true)`"
([Keystore](https://developer.android.com/privacy-and-security/keystore);
[StrongBoxUnavailableException](https://developer.android.com/reference/android/security/keystore/StrongBoxUnavailableException)).
So falling back to the TEE is the app's own decision, and the token it stamps must come from
what the key actually is (`KeyInfo.getSecurityLevel()`), never from what was requested. That
matches `future/0038`'s "stamps what it actually got". `getSecurityLevel()` arrived in API 31;
the older `isInsideSecureHardware()` "returns `true` if the key resides inside secure hardware
(e.g., Trusted Execution Environment (TEE) or Secure Element (SE))" and cannot tell the two apart
([KeyInfo](https://developer.android.com/reference/android/security/keystore/KeyInfo), retrieved
2026-11-09). Honest stamping still works below API 31, by construction:
- **API 31 and later:** stamp from `getSecurityLevel()`. Its return set also holds `UNKNOWN`,
  `UNKNOWN_SECURE` and `SOFTWARE`: only `STRONGBOX` (→ token 2) and `TRUSTED_ENVIRONMENT` (→ `tee`)
  map to a token, and anything else is refused, so a level added later never becomes a stamp.
- **API 30 (Android 11):** request StrongBox; a key that generates is StrongBox (the request
  throws otherwise), so it is stamped 2. On the throw, generate without the flag and read
  `isInsideSecureHardware()`: `true` is stamped `tee`, `false` is refused. That a key lands in
  StrongBox only when StrongBox is requested is inference (no reference page states the flag's
  default). If a device ever did otherwise, the key would be stamped `tee` while in StrongBox: an
  under-claim, never an over-claim, which keeps ADR 0016's honesty rule.

**Minimum Android version: API 30 (Android 11).** Google's device data of 2026-10-01 puts
Android 12 and later at 77.7% of active devices and Android 11 and later at 88.2%
([heise, 2026-10](https://www.heise.de/en/news/Android-version-distribution-in-October-2026-Android-16-leads-11504842.html),
retrieved 2026-11-09; these count Play-connected devices only). The two-path stamping above admits
Android 11 for one extra code branch. Below API 30 the floor would cost more than it gains: a
per-use key accepts biometrics only (the deprecated
`setUserAuthenticationValidityDurationSeconds` text; **unverified** verbatim), which brings back
enrollment invalidation, excludes phones without a strong biometric, and loses the PIN fallback
that matches iOS. (Operator, 2026-11-09: the API 30 floor with this stamping, over API 31.)

**User presence.** The match for iOS's `.userPresence` (biometry or passcode, on every use) is
`setUserAuthenticationParameters(0, AUTH_BIOMETRIC_STRONG | AUTH_DEVICE_CREDENTIAL)` (API 30, the
minimum above); a timeout of 0 means authentication on every use of the key, through
`BiometricPrompt.authenticate` with a `CryptoObject`
([KeyGenParameterSpec.Builder](https://developer.android.com/reference/android/security/keystore/KeyGenParameterSpec.Builder)).
Other points from the same reference:
- **The root key can be destroyed by ordinary phone actions.** A biometric-only key is
  invalidated when a new biometric is enrolled (unless `setInvalidatedByBiometricEnrollment(false)`),
  and every auth-bound key is irreversibly invalidated when the secure lock screen is removed. For
  this app that is root loss: re-root and re-pair, ADR 0014's first-class outcome, the same one the
  iOS app states on screen for its own case (beta-2:`ios/ProxenosRoot/ProxenosRoot/ContentView.swift:134-141`).
  The lock-screen trigger cannot be designed away for a key that requires user authentication.
  The enrollment trigger can be avoided: the same page says a per-use key is invalidated on
  enrollment "unless `setInvalidatedByBiometricEnrollment(boolean)` is used … or
  `KeyProperties.AUTH_DEVICE_CREDENTIAL` is specified", and a key that accepts the device
  credential loses nothing by it, since anyone who can enroll a biometric already knows the
  credential (inference). The build still tests both triggers on a device. See the risk "Silent
  root loss" below.
- **Generation may need an enrolled biometric.** The same reference says a per-use key needs "at
  least one biometric" enrolled when it is generated. Whether accepting the device credential
  lifts that on a phone with no strong (Class 3) biometric, such as one with only face unlock that
  `AUTH_BIOMETRIC_STRONG` never accepts, is **unverified**: a device test for the build.
- `setUnlockedDeviceRequired` was unreliable on Android 12–14; Google says to rely on it only
  from Android 15.

Two open points for the build:
- **Batches.** The iOS app covers a batch of signatures with one `LAContext`
  (beta-2:`ContentView.swift:1042-1046`). With a per-use key, "each operation involving a specific
  key must be individually authorized by the user"
  ([Keystore](https://developer.android.com/privacy-and-security/keystore)), so N signatures mean
  N prompts; a key with a time window can't take a `CryptoObject` with device-credential auth
  ([biometric auth guide](https://developer.android.com/training/sign-in/biometric-auth)). The
  count is not small: one approval signs a cert for every member, existing and new (each ceremony
  re-mints them all; `:486-497`), and the snapshot, and, when the ceremony replaces the grant set,
  each grant record and the set itself
  (beta-2:`ios/ProxenosRoot/ProxenosRoot/CeremonyEngine.swift:465-478`, `:511`; the grant
  signatures sit under `if case .replace` at `:524`, `:530-536`, `:544-546`). A request covering
  10 devices that replaces a grant set of 8 is 20 signatures, and 20 prompts with a per-use key;
  adding one phone to a ten-member mesh signs 11 certs. The alternative, a key that stays usable
  for a few seconds after one prompt, spares the approver but no longer ties each signature to one
  approval (the prompt is then not bound to a `CryptoObject`, per the guide above). Which one the
  app uses shapes the approval screen, so the build plan decides it in its approval-surface
  review; how each feels needs a device.
- **StrongBox with per-use auth (unverified).** No stated limit was found, and a StrongBox may rely on the TEE
  to enforce biometric auth (IKeyMintDevice.aidl). The build should read
  `KeyInfo.isUserAuthenticationRequirementEnforcedBySecureHardware()` on real devices.

**Android Protected Confirmation is not a foundation.** A trusted-UI confirmation of the diff
would be attractive, but `ConfirmationPrompt` "requires dedicated hardware-support and may not
always be available"
([ConfirmationPrompt](https://developer.android.com/reference/android/security/ConfirmationPrompt)),
AOSP commits in 2023–24 set out to "sunset the APC API" for low adoption
([commit 3d9d1778](https://android.googlesource.com/platform/frameworks/base/+/3d9d17788fb713787bda740a335304d1b346e19b)),
and a later commit reverted part of that
([commit 38359725](https://android.googlesource.com/platform/frameworks/base/+/38359725ef30bb653ebe0574f4e34c994ecc82de)).
Its current status is **unverified**; the approval surface should not depend on it.

**Key attestation.** A verifier walks the chain to a Google root, checks each certificate
against `https://android.googleapis.com/attestation/status`, and reads the KeyDescription
extension (OID 1.3.6.1.4.1.11129.2.1.17), whose security level is Software, TrustedEnvironment
or StrongBox, alongside the verified-boot state and bootloader lock
([key attestation](https://developer.android.com/privacy-and-security/security-key-attestation);
[AOSP attestation](https://source.android.com/docs/security/features/keystore/attestation)).
A new root began signing chains on 2026-02-01, and devices launching with Android 16 support only
remote key provisioning (same page). Without verifying attestation, the custody token in a cert
is the phone OS's word: a rooted OS can claim StrongBox for a software key. That is the same
standing the iOS root's `se` token has today (self-attested, ADR 0016 ⑥), and the licensing scope
line keeps attestation out of the sovereign tier. Attestation stays a managed-tier tool.

**Signature and key format.** No Android page states the encoding, but the evidence points one
way: Java SE distinguishes the raw `…withECDSAinP1363Format` names from plain `…withECDSA`
([Java standard names](https://docs.oracle.com/en/java/javase/21/docs/specs/security/standard-names.html)),
Android lists only `SHA256withECDSA`
([Signature](https://developer.android.com/reference/java/security/Signature)), and the reference
KeyMint returns `to_der()` ([ec.rs](https://android.googlesource.com/platform/system/keymint/+/refs/heads/main/boringssl/src/ec.rs)).
So the signer returns DER `SEQUENCE { r, s }`, and the Android shim converts it to 64-byte
r‖s, left-padding each value to 32 bytes. `getEncoded()` on the public key is X.509
SubjectPublicKeyInfo ([Key](https://developer.android.com/reference/java/security/Key)); the
X9.63 point is `0x04 ‖ x ‖ y` from `ECPublicKey.getW()`. A conformance vector for the DER→r‖s
conversion (short r or s, high-bit values) belongs in the build's first milestone.

## 2. Play Integrity device recall

**What it is.** Device recall gives a developer account three bits per device, held on Google's
servers. Verified against the source: it "is available in beta and subject to change"; the bits
are "stored for 3 years after the last read or write access"; "all the apps in your Google Play
developer account have access to the same three values per device"; a write stores its month
and year, can take up to 30 s to read back, and can be made for up to 14 days with a verified
token; the bits survive reinstall and device reset
([device recall](https://developer.android.com/google/play/integrity/device-recall);
[verdicts](https://developer.android.com/google/play/integrity/verdicts)). This confirms
the facts in `future/0190`'s summary (`:123-137`). It also needs a recent Play Store and Play
services, a Play-licensed user account, and no emulator.

**What it adds over the free-relay-tier design.** A reset-surviving per-device marker, which
nothing self-hosted can give. The relay tier's own state (rate limits per relay credential on
the project's servers) survives nothing on the device but depends on no vendor.

**What it costs.**
- **Google sees every call.** Each request carries the package, version, signing certificate,
  Play licence state and a key attestation certificate to Google; standard requests are decrypted
  only by Google's `decodeIntegrityToken`
  ([standard requests](https://developer.android.com/google/play/integrity/standard);
  [terms](https://developer.android.com/google/play/integrity/terms)). The terms say the data is
  deleted after a "fixed retention period" they don't state.
- **It requires a Play install.** Since May 2025, on Android 13 and later, the optional signals, recall included, need
  the app installed or updated by Google Play
  ([improvements](https://developer.android.com/google/play/integrity/improvements)).
- **It narrows the device set.** On Android 13+, `MEETS_DEVICE_INTEGRITY` needs a locked
  bootloader and a certified image
  ([verdicts](https://developer.android.com/google/play/integrity/verdicts)); GrapheneOS
  documents apps that ban it through Play Integrity
  ([GrapheneOS attestation guide](https://grapheneos.org/articles/attestation-compatibility-guide)).
- **F-Droid.** F-Droid's inclusion policy refuses Google Play Services and asks upstream for "a
  FLOSS alternative or a build flavour" without them
  ([Inclusion Policy](https://f-droid.org/docs/Inclusion_Policy/)). One APK cannot both call Play
  Integrity and ship on F-Droid: an Android app that wants both needs two build flavours, and
  any free-tier rule would have to serve the flavour without it.

**Reading.** Recall is design input for the free relay tier's abuse limits, not a dependency.
The free tier's release gate is still undecided, and device identity via Play Integrity is one
option among several in that track's design, not a choice. The decision most likely to be
regretted is keeping the abuse record **only** in Google's beta three bits: if Google changed or
withdrew the feature, the record would vanish, and F-Droid users would already be excluded.

## 3. The binding

Three ways for Kotlin to reach `proxenos-mesh-cert`:

**A. Hand-written JNI glue (the `jni` crate).** `jni` 0.22 is MIT/Apache-2.0, describes itself
as a "(mostly) safe" interface, and exports `extern "system" fn Java_…` entry points from a
`cdylib` ([docs.rs/jni](https://docs.rs/jni/latest/jni/)). `System.loadLibrary` needs a `.so`, so
the crate gains `cdylib`. The glue can take and return `jbyteArray`, so the JVM owns returned
buffers and the C ABI's `pxm_buf_free` has no Android caller. `jni` is already in the main
workspace's lockfile as a transitive dependency (via the desktop app's and the mesh resolver's stacks), though not in the
FFI workspace's lock.
- For: no generated code; the only Kotlin dependency is the SDK; about 11 thin functions; it is
  the path byzantion/phase-1 named (`:1233-1234`).
- Against: a third hand-maintained surface beside the C header and Swift; JNI names are coupled
  to the Kotlin package and class.

**B. UniFFI.** Version 0.32.2 (2026-09-23), MPL-2.0, still 0.x
([crates.io](https://crates.io/api/v1/crates/uniffi)). Kotlin bindings rely on JNA 5.12 or later
([Gradle docs](https://mozilla.github.io/uniffi-rs/latest/kotlin/gradle.html)). It supports
foreign traits (Rust calling a Kotlin implementation) and async
([foreign traits](https://mozilla.github.io/uniffi-rs/latest/foreign_traits.html);
[futures](https://mozilla.github.io/uniffi-rs/latest/futures.html)), and generates Swift too, so
it could replace the iOS C ABI.
- For: one interface definition for both platforms; callbacks and async if ever needed.
- Against: the largest permanent surface: a 0.x dependency, a bindgen step, generated Kotlin and
  Swift to regenerate on every bump, plus JNA and its R8 keep rules. Its advantage is callbacks,
  and the ratified design has none: the platform drives the sequence (build bytes → sign
  natively → assemble).

**C. JNA directly over the existing C ABI.** Apache-2.0 or LGPL
([JNA README](https://raw.githubusercontent.com/java-native-access/jna/master/README.md)). It
needs no new Rust beyond `cdylib`, but Kotlin then marshals out-pointers and must call
`pxm_buf_free`, and reflection-based mapping needs R8 keep rules
([JNA FAQ](https://raw.githubusercontent.com/java-native-access/jna/master/www/FrequentlyAskedQuestions.md)).
The call overhead is not expected to matter for a few provisioning calls.

**Cross-compiling, for every option.** `aarch64-linux-android` and the other Android targets are
Tier 2 without host tools, supported against the most recent LTS NDK
([platform support](https://doc.rust-lang.org/rustc/platform-support.html);
[Android targets](https://doc.rust-lang.org/rustc/platform-support/android.html)); `cargo-ndk`
(Apache-2.0/MIT) drives the build
([cargo-ndk README](https://raw.githubusercontent.com/bbqsrc/cargo-ndk/main/README.md)). Google
Play requires apps targeting API 35 and later to support 16 KB memory pages on 64-bit devices,
and from 2027-02-01 "if your app updates don't support 16 KB memory page sizes, you won't be able
to release these updates"; NDK r28 and later align to 16 KB by default
([page sizes](https://developer.android.com/guide/practices/page-sizes)). Whether a Rust
`cdylib` linked through NDK r28 inherits that alignment is **unverified**; the build checks the
`.so`'s LOAD alignment. F-Droid documents NDK builds as "much more sensitive" for reproducibility
(an exact NDK, pinned toolchain, `--build-id=none`) and has no documented Rust recipe
([Reproducible Builds](https://f-droid.org/en/docs/Reproducible_Builds/)).

**Where the `unsafe` goes.** Every option has some. A JNI or JNA layer can live inside the
existing quarantined `ios/mesh-cert-ffi` workspace (adding `cdylib`, and `jni` behind
`cfg(target_os = "android")` for A), which adds no crate to CLAUDE.md's `unsafe` allow-list, but
leaves an `ios/` path and "C-interface shim" wording that no longer describe it. The other two
shapes each change a project rule:
- rename the workspace (for example to a platform-neutral path), which touches the CLAUDE.md
  allow-list line, CI jobs, the iOS build script and the PRD references; or
- add a sibling quarantined crate (for example `android/proxenos-mesh-cert-jni`), which adds an
  entry to the allow-list.
Both are **OPERATOR** items (Decision 3).

## 4. A single-screen Compose twin

**How the iOS app moves data.** Everything moves as files: a ceremony request arrives through
`.fileImporter` (beta-2:`ContentView.swift:147-152`, `:963-970`), the app signs with a Secure
Enclave key under `.privateKeyUsage + .userPresence`
(beta-2:`SecureEnclaveSigner.swift:17`, `:47-50`), and writes `root-pub.sec1`, the snapshot and
the grant set to Documents for a `ShareLink` (beta-2:`ContentView.swift:1075-1085`, `:113-119`).

**What is platform code, free to differ:**
- the signer (Keystore P-256 behind `BiometricPrompt`);
- file intake (`ACTION_OPEN_DOCUMENT`, which needs no permission:
  [documents and files](https://developer.android.com/training/data-storage/shared/documents-files))
  and export (`ACTION_SEND` / the share sheet);
- the QR code, layout, colours and error sheet.

**What must be byte-identical:** every row the approver reads. The render fixture
`crates/proxenos-grants/tests/vectors/grant-approval-render-v1.json` pins five set-level rows and
six grant cards as `{label, value, emphasis}` rows with a closed emphasis set. Its only judge
today is the iOS test `theRenderFixtureRowsMatchTheViewModel`
(beta-2:`ios/ProxenosRoot/ProxenosRootTests/GrantVectorTests.swift:427-484`); the Rust side
checks only that the inputs are valid, because "no Rust approval-renderer exists"
(beta-2:`crates/proxenos-grants/tests/integration/render_fixture.rs:4-12`). Seat lines also
embed the confirmation words, which have their own fixture
(`crates/proxenos-mesh-cert/tests/vectors/confirmation-words-v1.json`). Dates and durations are fixed-UTC `en_US_POSIX` text
(beta-2:`GrantDiff.swift:807-841`), so Kotlin formats with `java.time` and `Locale.ROOT`, never
the device locale.

**The gap.** Some text the approver reads is outside every fixture: the section headers, the
Approve button title with its counts (beta-2:`GrantDiff.swift:878-913`), the rebuilt banner
(`:870`), the membership and relay rows (beta-2:`ContentView.swift:349-394`), and the baseline
health copy (beta-2:`ApprovalCopy.swift:13`, `:90`). With one renderer that is a single source
of truth; with two, they could disagree on the very button text the person approves.

**Reading.** The render vectors should be the conformance contract for a second renderer: a
Kotlin unit test loads both fixtures from the repo and asserts each card's full row list in
order, as the iOS test does. Before the Android renderer ships, the fixture grows to cover the
headers, the Approve title and the membership/relay rows, and the iOS test judges the extension
first.

## 5. The bounded-egress tripwire

**What iOS enforces.** On beta-2 `ios/tools/assert-bounded-egress.sh` runs six checks: network
APIs only in `EntitlementClient.swift`; no App Transport Security exception; the signing files
byte-unchanged except listed approved changes; one entitlement origin per ring; pinned product
ids; and only the two policy URLs handed to the system (beta-2:`ios/tools/assert-bounded-egress.sh:5-11`,
`:53-70`). Its stated limit: "a tripwire for accidental widening, not a sandbox". `main`'s copy
has checks 1–3 only.

**The app speaks the network.** `EntitlementClient.swift` is the one network client (the
subscription's nonce and subscribe calls, one origin per ring, redirects refused;
beta-2:`ios/ProxenosRoot/ProxenosRoot/EntitlementClient.swift:6-29`). So an Android twin with a
subscription must hold `android.permission.INTERNET`; dropping it is open only to a build without
the subscription, or to a design that moves the subscription into a separate app.

**What Android offers.**
- **`INTERNET` is enforced below Java.** It "allows applications to open network sockets"
  ([Manifest.permission](https://developer.android.com/reference/android/Manifest.permission#INTERNET));
  socket creation without it is refused by a BPF program in the kernel
  ([netd.c](https://android.googlesource.com/platform/packages/modules/Connectivity/+/refs/heads/main/bpf/progs/netd.c)),
  so it binds native code too. It is per app; a separate `android:process` in the same app would
  still hold it (**unverified**).
- **Library manifests merge into the app's**, so a dependency can add a permission; the merge
  report lists where each came from, and `tools:node="remove"` strips one
  ([manage manifests](https://developer.android.com/build/manage-manifests)).
- **Network Security Config governs trust and cleartext, not whether the app connects**
  ([security config](https://developer.android.com/privacy-and-security/security-config)); its
  cleartext flag is "honored on a best effort basis"
  ([NetworkSecurityPolicy](https://developer.android.com/reference/android/security/NetworkSecurityPolicy)).
  It is the analogue of iOS check 2, not check 1.
- **The built APK can be read:** `aapt2 dump permissions`
  ([aapt2](https://developer.android.com/tools/aapt2)) and `apkanalyzer manifest permissions` /
  `dex packages` ([apkanalyzer](https://developer.android.com/tools/apkanalyzer)).

**Reading: the cheapest honest tripwire.** Port checks 1–3 and add one check on the built APK:
- the merged APK's permission list, diffed against a committed allowlist (`INTERNET` plus what
  billing needs), which catches a dependency's manifest adding one;
- a grep of the Kotlin sources for network symbols (`java.net`, `javax.net`, `okhttp3`,
  `HttpURLConnection`, `Socket`, `WebView`, `ktor`), allowed only in the entitlement client, plus
  no `cleartextTrafficPermitted="true"` and no user trust anchors;
- the Kotlin signing files byte-diffed against the base, with listed approved changes.

Its limit, stated as iOS states it: it reads sources and the manifest, not behaviour. Dependency
bytecode, reflection, and the native library (which can call `socket()` directly while the app
holds `INTERNET`) are invisible to it; resisting a deliberate evasion stays the reviewer's job.

## Decisions for the operator

**Decision 1: where this note lives (ruled 2026-11-08).** In the repo, beside the PRD skeleton.

**Decision 2 (OPERATOR, permanent if adopted): StrongBox only, or the TEE too.**
- *Option A, cheapest alternative: StrongBox only.* No new token. The app refuses honestly on a
  phone without StrongBox, naming the reason. It excludes the phones without StrongBox, a share
  no official source states.
- *Option B: add `KEY_PROVENANCE_TEE` (recommended).* A const append plus a verifier arm in
  `proxenos-mesh-cert`, and a third variant in the closed `ExternalKeyCustody` enum
  (`crates/proxenos-mesh-cert/src/lib.rs:1420`). Both are append-only and permanent (ADR 0016 ⑥:
  the field and reject-unknown are the one-way door, not the token list; not a `format_version`
  bump). The intent is already recorded in `future/0038`: the signer requests StrongBox first,
  stamps what `KeyInfo.getSecurityLevel()` reports (`STRONGBOX` → 2, `TRUSTED_ENVIRONMENT` →
  `tee`, anything else refused; on API 30 the StrongBox-request-then-`isInsideSecureHardware()`
  path of section 1; minimum API 30), and `Production` accepts `tee`.
- *Why B:* the CDD requires a TEE-backed keystore on secure-lock-screen devices and only
  recommends StrongBox. Without attestation (the sovereign rule), custody is self-attested on
  either tier; the token is an honest label, not a proof. Option A buys no stronger guarantee for
  the phones it admits.
- *What would change it:* evidence that TEE-backed keys are routinely extractable on current
  devices, or the CDD making StrongBox mandatory for the app's target API level.
- Never stamp a TEE key as StrongBox (ADR 0016), and never stamp hardware keys as dev-software.

**Decision 3 (OPERATOR, permanent if adopted): the binding, and where its `unsafe` lives.**
- *Cheapest alternative, recommended: hand-written JNI glue over the existing core*, as
  byzantion/phase-1 left open. It needs one thin 0.x crate (`jni`) and no bindgen step or
  generated code. The UniFFI trigger has fired, and
  the reconsideration's answer is "not yet": the design has no callbacks, which is UniFFI's
  advantage. Revisit if Rust must call into Kotlin, or if the FFI surface outgrows the
  provisioning primitives (the trigger's second half, still open).
- *UniFFI:* worth it only with callbacks or async, or if replacing the iOS C ABI too becomes the
  goal.
- *Where the `unsafe` lives* (each OPERATOR, because CLAUDE.md's allow-list is a project rule):
  (i) inside the existing `ios/mesh-cert-ffi` workspace, with no allow-list change but a
  misleading path; (ii) a rename to a platform-neutral path (one allow-list line edited, plus CI
  and the iOS build script); (iii) a sibling quarantined crate (one allow-list entry added).
  Recommendation: (ii), since a shared shim under `ios/` misdescribes itself to every later
  reader. (i) is the cheapest if the rename's churn isn't wanted now.
- *What would change it:* a need for Rust-driven signing (a callback), or a third platform
  binding.

**Decision 4 (OPERATOR): Play Store distribution of an AGPL-3.0-only app: open.**

**Decision 5: depth (ruled 2026-11-08).** No prototype code; Kotlin appears only as text.

**Not decided here, recorded for the PRD:**
- **Play Integrity.** Design input for the free relay tier's abuse limits; never a sovereign-tier
  requirement (invariants.md). If the free tier ever uses recall, keep the project's own record
  and treat recall as one optional input; any Play-only signal needs an F-Droid-flavour answer.
- **The render fixture extension** (section 4) is a prerequisite for a second renderer, not a
  choice.
- **The egress check** (section 5) ports with the app; the companion-app split is the only way
  to keep the signer without `INTERNET`, and it is listed as an alternative, not recommended.

## Risks and what would change a reading

- **Silent root loss.** Removing the screen lock destroys an auth-bound root key, and so can
  enrolling a biometric if the key is biometric-only (section 1). The person may not connect the
  phone setting to the mesh, and the loss means a re-root. Before the Android build writes code,
  its plan decides how the app warns about this (when the key is created, and in the app's
  standing text, as iOS does for its own case), how it detects an invalidated key and says so
  plainly, and what the recovery path is. The PRD skeleton's custody table carries it.

- **API churn.** The things most likely to move under the app: Protected Confirmation's status,
  the attestation roots (rotated 2026-02-01), Play Integrity's beta features, and the 16 KB page
  deadline (2027-02-01). None is load-bearing in the recommendations above, by design.
- **The mid-range phone.** The claims most likely to be wrong on a phone without StrongBox:
  that the platform falls back on its own (it throws); that recent phones all have StrongBox (the
  CDD only recommends it); and that per-use PIN fallback works everywhere (API 30+ only, which is
  why the minimum is API 30).
- **Batch approval UX.** Per-use keys mean one prompt per signature, and one approval signs a cert
  for every member, existing and new, and the snapshot, plus each grant record and the set when it
  replaces the grant set (section 1), so a modest request is a run of prompts, and a person
  tapping through a run tends to stop reading. The choice (a short auth window, or per-use with a
  `CryptoObject` per signature) changes what the approval surface promises; the build plan decides
  it in its approval-surface review and measures it on a device.
