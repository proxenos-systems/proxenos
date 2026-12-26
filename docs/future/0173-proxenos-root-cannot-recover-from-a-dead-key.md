# future/0173 — Proxenos Root cannot recover from a dead Secure Enclave key without an erase

> **Status:** Open
> **Kind:** deferred-refinement
> **Blocking:** After 1.0 (operator, 2026-12-23, rr-recheck-gates-2), in the track ux-phone (T3) of
> the release-readiness PRD
> (docs/prds/release-readiness/README.md, hoisted 2026-10-06). A dead root key
> fails loudly at Sign, and the recovery works: erase the device, set it up as
> new, and run the ADR 0014 re-pair (`tools/fleet/test-mesh.md`). That recovery
> was measured at 16–24 minutes, and most of it is the erase and the device
> setup, not the re-pair.
> **Trigger:** the next change to the ceremony SIGNING_FILES (bundle this into
> that review), or a dead key on a production phone.
> **Related:** `docs/future/0069` (the restore drill that surfaced it),
> `docs/prds/gortyn/results/restore-drill-0069.md`, ADR 0014 (re-pair),
> `ios/tools/assert-bounded-egress.sh` (SIGNING_FILES),
> `tools/fleet/test-mesh.md` → "Re-pair after the iPad is lost or erased",
> the release-readiness T8 PRD
> ([`t8-free-relay-tier.md`](../prds/release-readiness/t8-free-relay-tier.md)
> §D3, the purchase binding): re-pair moves a purchase through the counted
> restore-only rebind.

## What was observed

The `future/0069` drill ran on 2026-09-30, on an iPad with iPadOS 27.0.1. Twice,
a Finder "Restore Backup" (which erases first on this OS) brought back the root
key's keychain blob, but not a usable key.

- **The app reads "Secure Enclave root ready" over a dead key.**
  - `SecureEnclaveSigner.rootExists` (`SecureEnclaveSigner.swift:34-35`) checks
    only that the blob loads from the keychain.
  - `loadOrCreate` (`:39-44`) wraps any blob it finds without error.
  - The label at `ContentView.swift:48-50` follows `rootExists`.
- **The failure appears only at Sign**, after the floors pass. It surfaces as
  raw text in the generic error alert:
  `Error Domain=CryptoTokenKit Code=-10 "<sepk:p256(d) kid=…>: unable to sign digest" … AKSError=-536363001`.
  The first `signer.sign` is at `CeremonyEngine.swift:478`, and no Touch ID
  prompt appears.
- **Nothing in the app can clear the dead root.** There is no `SecItemDelete`
  anywhere in the app. The only way back to Create root is Erase All Content
  and Settings, then set up as new. On a development build that also means
  Trust, Developer Mode and a reinstall. Measured:

  | Re-pair | Total | Erase, setup and reinstall |
  |---|---|---|
  | to root-2 | 23m36s | 15m44s |
  | to root-3 | 16m20s | 8m39s |

## The proposal (three parts, separable)

1. **Offer a reset only after the key has proven dead.** When `signer.sign`
   fails with the SE's refusal, replace the raw alert with plain words, for
   example: "This root can no longer sign (this happens after a restore or an
   erase). Start a new root? The mesh must then be re-paired."
   - Accepting deletes the root blob, the baseline, the anchor and the witness,
     then returns to Create root.
   - It is reachable only from that failure, so it can never destroy a working
     root. That means no extra confirmation is needed, and it adds nothing an
     attacker could not already do.
2. **Make "root ready" honest.** Either rename the label to what it checks (a
   stored root, not a usable one), or add a liveness check. A real liveness
   check has to sign, and the key's `.userPresence` access control makes every
   sign prompt for Touch ID. So a proactive check costs a prompt per use.
   Option 1's in-context message may be enough on its own.

3. **Never seed a baseline beside a key that was already there** (added 2026-12-25, from the review of
   #1085). `createRoot` (`ContentView.swift`) writes an epoch-0 baseline whenever it finds none, also
   when the signer loaded an existing key. It takes a keychain read that fails at launch and a lost
   baseline together. Fix: write it only for a key just made, which the signer has to report.

**Not proposed here:** a general "retire this root" for a *live* key. It
destroys the only root. It adds little for an attacker, since anyone holding the
unlocked device and its passcode can already sign a malicious ceremony. But an
accidental press costs a full re-pair, so it needs its own decision and a typed
confirmation.

## Why it is not a quick patch

- Clearing the root means deleting the keychain items that
  `SecureEnclaveSigner.swift` and `Baseline.swift` own. Both files are on the
  byte-unchanged SIGNING_FILES list that `ios/tools/assert-bounded-egress.sh`
  enforces, so this is a reviewed change to the signing surface.
- The delete order matters, because a partial delete leaves some other state
  behind. The save order is baseline → anchor → witness. The existing loss
  branches (no blob, no records, anchor only) already give each partial state a
  defined screen, so a reset interrupted midway must land on one of them.
- The design must decide which it deletes first, the witness or the records:
  - witness first: a half-finished reset leaves the banner, as if the device
    had been restored;
  - records first: it leaves "no record of what it last signed".
