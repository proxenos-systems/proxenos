# Mesh-cert crypto: prior art & adversarial review

A design-validation companion to [`proxenos-mesh-cert`](../../crates/proxenos-mesh-cert/README.md)
(the frozen device-trust primitives) and the mesh sections of
[`invariants.md`](invariants.md). It answers two questions we want on the
record for the trust-critical crypto:

1. **Are we rolling our own cryptography anywhere?** (The answer we want, and
   have: *no.*)
2. **Does the certificate handling survive a hostile read?** (No live exploit;
   a short list of honest hardening notes.)

This is a point-in-time review of the handling as frozen at byzantion/1.2,
extended by the byzantion/2.3 phone ceremony. It is grounded in the cited
prior-art systems, not an exhaustive literature search.

## We do not reinvent cryptographic primitives

"Don't roll your own crypto" is a hard rule here, and the mesh-cert design
keeps it. Every load-bearing mechanism is a recognized, battle-tested
construct used in a standard way; the primitives are all off-the-shelf
(P-256/ECDSA from the `p256` crate, SHA-256, SEC1 key encoding, RFC 6979
deterministic signing for the software root, Apple Secure Enclave / Android
StrongBox platform keys). Nothing invents a signature scheme, a KDF, a custom
MAC, or a bespoke handshake.

The *trust constructs* are equally conventional. Each maps directly onto an
established system:

| Mechanism in `proxenos-mesh-cert` | Established prior art |
|---|---|
| Atomic signed membership snapshot + monotonic-epoch rollback check + re-verification of a blob served by an **untrusted cache** against a pinned anchor | **The Update Framework (TUF)** / **Uptane** — this reads almost verbatim as TUF's *snapshot* role plus its version-number rollback rule ("reject any version ≤ trusted") and its untrusted-mirror threat model |
| Custom-binary (non-X.509) CA cert binding a transport key + role/groups + a `not_before`/`not_after` window, signed by a self-hosted root whose key never touches the nodes | **Nebula** (Slack / Defined Networking) — the code explicitly credits *"the Nebula field model"* for carrying both validity bounds |
| An out-of-band, owner-held signing root authorizes mesh membership; the coordinator only *distributes* the signed state and is never trusted for authorization | **Tailscale Tailnet Lock** — the closest whole-system match by purpose and threat model (a device-held key signs node-key authorizations the control plane merely relays) |
| The public key **is** the address — dial-by-key, no overlay IP, the same key that names the endpoint secures the channel | **iroh** (`EndpointId`) / **libp2p** (`PeerId`) — the self-certifying-address substrate we sit on; `endpoint_id` in the cert *is* the iroh `EndpointId` |
| A personal-device secure element as the durable trust root, with **out-of-band QR + short-hash fingerprint** verification of the root public key | **Keybase** sigchains, **Signal** safety numbers, **Matrix** cross-signing (SAS / QR device verification) |
| `key_provenance` as a signer-asserted custody-class tag (`se` / `strongbox` / `dev_software`), reject-unknown, policy-gated | **FIDO2 / WebAuthn** *self attestation* — a self-asserted claim about key protection with no attestation chain (the stronger, vendor-rooted variant is Android Key Attestation / Apple App Attest, which we deliberately omit — see below) |
| Build the canonical payload bytes in-process, sign in the secure element **outside** the process, reattach the raw `r‖s` | textbook **HSM / PKCS#11 detached signing** (`external_cert_payload_bytes` → sign on device → `assemble_cert`) |

The grant plane (gortyn/1.1, ADR 0029) adds a sixth signed family and reuses
the same discipline; its constructs map just as directly:

| Mechanism in `proxenos-mesh-cert::grant` | Established prior art |
|---|---|
| Root-signed authorization records distributed as a monotonic signed **set**, where revocation is **omission** from the next set and rollback is blocked by install-iff-greater | **TUF** again (its *targets*/*snapshot* pair and version rule — the same construct already credited above for membership snapshots), plus **Chrome CRLSets** / **Firefox CRLite**, which both concluded that pushing a signed offline-verifiable revocation snapshot beats online status checking (OCSP) |
| Per-operation authorization decided entirely offline at the enforcement point, with no decision service anywhere on a verify path | **Macaroons** (Google) and **Biscuit** — offline-verifiable capability tokens. One deliberate difference, worth stating: those attenuate *holder-side* by chaining, whereas a single factor signature expresses no chain, so the grant plane narrows only at **mint** (ADR 0029 decision 7) |
| A counted use budget spent against a **seat-local** ledger — no distributed counter, no consensus — with an explicit "local root can reset it" honesty statement | **EMV offline counters**: the same accept-local-accounting-to-avoid-an-online-authority trade every offline-capable payment card makes, including the same acknowledged floor |
| Per-class, per-version domain labels, so a signature can never be reinterpreted under another class's parser | **BIP-340 tagged hashes**, **TLS 1.3 `HkdfLabel`**, **COSE `Sig_structure`** context strings, and SSH's own `SSHSIG` magic preamble |
| Committed golden vectors + a freeze table as the conformance contract between the Rust verifier and the Swift signer | **NIST CAVP** known-answer tests; **RFC 8448** (byte-exact TLS 1.3 traces) and **RFC 7520** (worked JOSE examples) as whole-document precedents; **Project Wycheproof** for adversarial vectors; **Noise** and **Google Tink** for cross-implementation suites |

One property here is stronger than the JOSE/JWT comparison suggests: because
signing is P-256 with **RFC 6979** deterministic nonces, a committed signature
is a pure function of key and message, so the vectors pin the signature bytes
themselves. JOSE's ECDSA uses a random nonce, so its published examples can
only pin the signing *input* and then verify — a strictly weaker check.

## What is actually ours

The contribution is the **integration**, not any new primitive — and it is an
architecture decision, not a cryptographic one. The non-obvious move is
collapsing two layers that every comparable mesh keeps separate: Nebula and
Tailscale bind the transport key *and* allocate an overlay IP as the routable
name; libp2p/iroh use the key as the name but ship no membership/authorization
layer. `proxenos-mesh-cert` makes the self-certifying iroh dial-key **itself**
the certificate subject and the membership-set element, and deletes the
overlay-IP namespace entirely (ADR 0015: "the allocator rule is dissolved — no
address allocation exists"). Around that it wraps a TUF-style epoch-versioned
signed membership snapshot, a single phone-Secure-Enclave root, device-scoped
omission-based revocation, and a provenance-class + verifier-policy split.

That specific composition ("Tailnet Lock's untrusted-coordinator-plus-out-of-
band-root topology + Nebula's cert field model, retargeted onto iroh's
key-as-address substrate, with the overlay-IP namespace dropped") reads as
coherent and could not be found as an existing product — but it is a
recombination of standard parts. The finer refinements (the type-tagged
`transport_key_kind` reversibility hedge, three-key non-unification enforced at
mint *and* verify, the issuer-claim-is-never-a-key-source chain walk, the
external-signer stamping discipline) are careful engineering hygiene, not new
trust constructs.

## Adversarial review

An independent hostile read of the core crate ([`lib.rs`](../../crates/proxenos-mesh-cert/src/lib.rs)),
the C-ABI shim ([`ios/mesh-cert-ffi`](../../ios/mesh-cert-ffi/src/lib.rs)), the
byzantion/2.3 Swift ceremony, and both production consumers
([`proxenos-agora/src/store.rs`](../../crates/proxenos-agora/src/store.rs),
[`proxenos-mesh/src/supervisor.rs`](../../crates/proxenos-mesh/src/supervisor.rs))
found **no live exploit**. The design is consistently fail-closed. The
following attacks were tried and cleared:

- **Forged issuer claim** — the claim is resolved *byte-equal* against the
  pinned anchor and then verified with the **resolved pinned** key, never the
  claimed key. The claim is never a key source.
- **Cross-authority replay** — `authority_key_sec1` lives *inside* the signed
  payload and must byte-equal the pinned anchor (`SnapshotAuthorityMismatch`);
  a relabeled snapshot fails the signature under the pinned key.
- **Revocation strip / mix-and-match** — the whole snapshot is one signature,
  so stripping the inner list breaks the outer signature; a present-but-
  unverifiable inner list is a **hard error**, not a silent drop.
- **Non-canonical protobuf / re-encode skew** — sidestepped: verification is
  over the **stored** payload bytes, not a re-encode, so there is no
  verified-vs-interpreted byte skew.
- **Rollback** — both shipped consumers enforce install-iff-greater on the
  epoch, *including* refusing an equal-epoch-different-bytes snapshot (closing
  the same-epoch fork).
- **FFI memory safety** — `arg_slice` treats `len == 0` as an empty slice
  (NULL permitted) and rejects NULL with `len > 0`; `write_out` / `pxm_buf_free`
  are a matched same-allocator `Box` pair; the Swift side copies-then-frees
  exactly once on `PXM_OK`. No double-free, cross-allocator free, or
  uninitialized read.

## Hardening notes (not bugs)

None of these is exploitable in the current tree; they are defense-in-depth /
future-format-robustness observations, listed with their trigger so they are
not lost.

1. **No explicit cryptographic domain separation** across the three signed
   message types — **DISCHARGED at byzantion/5.1 (ADR 0019, `future/0042`
   Resolved)**: all three root-signed types now sign
   `LABEL || payload_bytes` under per-type, per-version, NUL-terminated
   labels, and cross-type separation is by construction (tested, including
   the contrived-payload arms). The v1-era observation, kept for the record:
   the single P-256 root key signed `CertPayload`, `SnapshotPayload`, and
   `RevocationPayload` as plain ECDSA over raw prost bytes with no
   context/type prefix, and cross-type confusion was prevented only
   *incidentally* — by protobuf field-1 wire-type divergence plus the
   pinned-key-at-a-fixed-tag requirement. Not exploitable, but emergent
   rather than designed in; the fix rode the v2 format bump exactly as the
   recorded trigger instructed.
2. **`key_provenance` is self-attested, not hardware-attested.**
   `VerifierPolicy::Production` rejects the *claim* `dev_software`, but a
   software key routed through the Secure-Enclave entry point is stamped `se`
   and passes `Production` — the crate "cannot and does not check the claim."
   This confers no privilege (the real gate is the pinned-key signature; all
   admitted members are equal in v1), and it is acknowledged in the design.
   The honest reading: `Production` means "the issuer *claims* hardware
   custody," not "the key is hardware-attested." A real App-Attest /
   key-attestation binding is the future hardening — consistent with hardware
   identity being named as a byzantion/2.4 honest-close (non-gating) item.
3. **Rollback resistance is caller-owned.** `AuthorizedSet::from_snapshot`
   returns any epoch; the install-iff-greater check lives in each consumer.
   Both production consumers do it correctly, but a future consumer that
   forgets the check would silently accept a rollback. A non-installable
   `VerifiedSnapshot` newtype that only an epoch-checking install path consumes
   would make the footgun unrepresentable.
4. **ECDSA signatures are malleable** (high-`s` accepted at verify). Inert
   here: signature bytes are never used as identifiers or dedup keys, so a
   malleated snapshot has the same payload/epoch and lands on the equal-epoch
   rollback refusal. Worth a one-line "enforce low-`s` on verify if signatures
   ever become identifiers."
5. **`verify_cert` does not enforce `endpoint_id.len() == 32`.** The length
   constraint is deferred to `to_id32` at set-build, and the live admission
   gate matches the TLS-verified 32-byte iroh `EndpointId`, so a malformed
   endpoint never enters the set. Latent only for a future *direct* `verify_cert`
   caller (the `future/0038` presentation-based / offline-verification flow the
   crate anticipates). Asserting the length inside `verify_cert` would keep the
   guarantee with the validator.
   *Closed at gortyn/1.1 — `verify_cert` now refuses a non-32-byte
   `endpoint_id` by name (`MalformedEndpointId`), so `to_id32` at set-build is
   no longer the only length gate and the cert no longer vanishes silently.*
6. **The capability slot was structurally unvalidated, and the envelope
   verifier was non-strict** (found and FIXED at gortyn/1.1; this review had
   not covered it). Cert tag 9 was opaque bytes to the whole cert plane: the
   only content constraint at any gate was `!is_empty() && != endpoint_id`,
   `verify_cert` never parsed it, and its sole structural check happened at
   *envelope*-verify time on a different code path — where clause 3 called
   dalek's permissive `verify()`.

   Those compose into a complete authorization bypass. Under a low-order
   public key the cofactorless equation `[S]B = R + [k]A` is satisfied by
   `S = 0, R = A` **for any message**, so a 64-byte constant verifies with no
   private key; the identity point is the zero-work case and the other seven
   need trivial grinding. Reproduced end to end before the fix. Two details
   make it sharper than it first looks: all-zeros is **not** an inert value
   (`y = 0` decompresses to a point of order 4, so a zeroed provisioning
   buffer produces a forgeable key by bug rather than malice), and nothing in
   the approval surface could have caught it — the confirmation words render a
   low-order key exactly like a sound one.

   Reachability was bounded by two preconditions — the attacker must complete
   an iroh handshake as some current member, and a weak key must have been
   root-signed into a cert — but **no control stood between those two states**.
   Not the Rust mint, not `verify_cert`, not snapshot install, not the Swift
   ceremony (which checked only `bytes.count == 32`).

   Fixed on both planes. `is_valid_capability_pubkey` (exactly 32 bytes, a
   canonical encoding, and a point of exactly prime order) is enforced at both
   mint sites and at `verify_cert`; clause 3 uses `verify_strict`. The order
   predicate needs **both** of its clauses and neither implies the other: the
   identity point IS torsion-free (it is the neutral element of every
   subgroup), so `is_torsion_free()` alone admits it, while a *mixed-order*
   key `A + T` is not low-order and `verify_strict` accepts it — yet ~1 in 8 of
   the honest holder-of-`A`'s signatures also verify under `A + T`, and
   `A + T` differs bytewise from `A` so `DuplicateCapabilityBinding` never
   sees it. No format bump: this is strictness-only verifier policy, and the
   frozen v3 golden vectors were recut only because they had carried filler
   byte patterns where keys belong — the assumption the fix removes.

   **Residual, deliberately not closed here.** The envelope's claimed issuer
   is still never cross-checked against the QUIC/iroh TLS-verified peer:
   presenter-independence is a recorded design property, so the capability
   signature remains the sole authorization signal at the mesh ingress. That
   is now sound because the signature is again unforgeable, but it means the
   transport contributes no independent barrier — worth revisiting on its own
   terms, not as a bug fix.

Two **systemic gaps** worth naming — consequences of the trusted-root model,
not defects:

- **No equivocation / split-view detection.** The root is trusted by design
  (the owner's own phone), so — unlike Certificate Transparency, where the log
  is untrusted — there is no consistency proof or gossip. A coerced authority
  could sign two different snapshots at the *same* epoch and nothing would
  catch it.
- **No freshness / timestamp role.** A valid current-epoch snapshot can be
  re-served indefinitely; only per-cert `not_after` windows bound liveness
  (a mild freeze-attack surface). TUF carries a separate timestamp role for
  exactly this; we do not.

## Platform custody: what iOS backup, restore, and erase actually do

The phone-root recovery story (ADR 0030 decisions 5 + 9, session-H
amendments; the restore witness; threat-model M2/M3) rests on specific iOS
storage semantics that are scattered across Apple documentation and DTS
forum answers and are widely mis-stated in circulation. This section is the
project's one explicit record of them — verified 2026-08-10 against the
sources cited, so a future reader can re-check the claims rather than
re-derive them.

**The matrix, per storage class:**

- **`kSecAttrAccessibleWhenUnlockedThisDeviceOnly` keychain items** — the
  baseline (`ceremony-baseline`), the anchor (`ceremony-baseline-anchor`),
  and the SE root's wrapped blob — ARE included in encrypted local and
  iCloud backups, UID-entangled, and DO restore to the SAME device: "always
  protected with the UID when being copied from the device during a backup,
  rendering it useless if it's restored to a different device"
  (Platform Security, [Keychain data protection](https://support.apple.com/guide/security/secb0694df1a/web));
  iCloud Backup "is also used to back up the local device keychain …
  restored only to the same device from which it originated"
  ([Security of iCloud Backup](https://support.apple.com/guide/security/sec2c21e7f49/web));
  DTS empirical matrix (iOS 12-era, mechanism unchanged since):
  [forums 93373](https://developer.apple.com/forums/thread/93373), and
  explicitly for erase-then-restore on the same hardware,
  [forums 682480](https://developer.apple.com/forums/thread/682480).
  Observed on hardware 2026-09-30 (`future/0069`, iPadOS 27.0.1): an
  encrypted AND an unencrypted Finder backup each restored the baseline,
  the anchor and the root's blob to the same device.
  **Consequence: a same-device restore is a rollback vector for these
  items.** The Apple API doc's "do not migrate to a new device" wording
  rules out only OTHER devices — a common misreading.
- **`kSecAttrAccessibleWhenPasscodeSetThisDeviceOnly` keychain items** —
  the restore witness (`ceremony-restore-witness`) — are NEVER backed up
  at all ("Aren't backed up", "Aren't included in escrow keybags",
  [Keychain data protection](https://support.apple.com/guide/security/secb0694df1a/web)),
  so no restore of any kind can bring one back; disabling the device
  passcode system-deletes the class. **This asymmetry — records restore,
  witness does not — is the entire restore detector.** Requires a
  passcode, which any signing-capable phone already has (`.userPresence`
  on the SE root is unevaluable without one).
  It covers only records under the name the app reads. Since #1085
  (2026-12-25) that is `systems.proxenos.Root` alone: after a restore from
  a backup made before the keychain move, the app shows no root and no
  restore warning, and signs nothing from the old records, as it does not
  read them (`owed/release-readiness/t13/98`).
- **Secure Enclave keys**: the private key never leaves the enclave; what
  the keychain holds is a wrapped blob only that specific SE iteration can
  use. "Erase All Content and Settings" is an SE **anti-replay boundary**
  ([the Secure Enclave](https://support.apple.com/guide/security/sec59b0b31ff/web)):
  after an erase, previously wrapped SE key blobs are permanently unusable
  — "erasing the device does result in a 'new' SE"
  ([forums 682480](https://developer.apple.com/forums/thread/682480);
  [SecItem: Pitfalls and Best Practices, forums 724013](https://developer.apple.com/forums/thread/724013)).
  The failure surfaces at USE time, not lookup: `SecItemCopyMatching`
  can succeed on a restored blob whose key is dead
  ([forums 749819](https://developer.apple.com/forums/thread/749819)) —
  there is no API to probe staleness short of attempting the operation.
  **Observed on hardware** (`future/0069`, 2026-09-30, macOS 27.0 /
  iPadOS 27.0.1; record `docs/prds/gortyn/results/restore-drill-0069.md`):
  Finder's "Restore Backup" ERASES the device before restoring, for an
  encrypted and an unencrypted backup alike, so the no-erase flow this
  review had left unresolved was not available to test. After each
  restore the root's blob loaded (the app read "root ready") and the
  first Sign failed at the SE (`CryptoTokenKit` `-10`, "unable to sign
  digest") — the use-time failure described above. The witness is correct
  under either outcome; through Finder on this platform, a restored phone
  could not sign.
- **App container files** marked excluded-from-backup die on restore but
  also on app deletion, and the exclusion attribute is non-sticky under
  common file operations (Apple: re-set it on every save) — which is why
  the witness is a keychain item, not a file. Keychain items surviving app
  deletion + reinstall is real but UNDOCUMENTED behavior (the iOS
  10.3-beta deletion was rolled back for compatibility,
  [forums 36442](https://developer.apple.com/forums/thread/36442); Apple's
  standing advice is "don't rely on that",
  [forums 730924](https://developer.apple.com/forums/thread/730924)). The
  witness only LEANS on it for ergonomics: if Apple ever deletes keychain
  on uninstall, baseline + anchor + witness + root all die together and
  land on the existing total-loss path — consistent, never a false alarm.
- **Device-to-device migration (Quick Start)**: SE keys are never usable
  on the new device (hardware-bound); whether `ThisDeviceOnly` keychain
  items transfer is contested between DTS statements and developer
  reports ([forums 788360](https://developer.apple.com/forums/thread/788360)
  vs [forums 112555](https://developer.apple.com/forums/thread/112555)).
  Moot for signing — a phone without the SE root cannot sign — but do not
  design anything new against either assumption without testing.

**Design consequences, stated once:** the root, baseline, and anchor stay
`WhenUnlockedThisDeviceOnly` deliberately — surviving a same-device
restore is the AUTHENTICATED-RESTORE half of ADR 0030 decision 9's
recovery story, and the rollback risk that survival creates is exactly
what the witness + reconciliation gate carries. Moving the records
themselves to the never-backed-up class would convert every restore into
total loss and every backup into a placebo. The witness carries no
secret and no identity: constant bytes whose only information is
presence.

The review read the frozen crate in full (including its tests), the crate
README, the FFI shim, the Swift ceremony flow, and both `AuthorizedSet`
consumers. Prior-art claims are grounded in the primary docs for each system
(TUF/Uptane specifications; Nebula; Tailscale Tailnet Lock; iroh/libp2p;
Keybase / Signal / Matrix verification; FIDO2/WebAuthn attestation; Android Key
Attestation / Apple App Attest). Every candidate security finding was
adversarially re-verified against the real code before landing here; the ones
that survived are the hardening notes above, and none is a reachable exploit.
