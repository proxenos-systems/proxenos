# owed/release-readiness/t13/98 — the root app's keychain service string is renamed before outside testers get builds

> **Status:** Fixed
> **Kind:** deferred-refinement
> **Owed-because:** later-phase
> **Blocking:** Pending: outside testers get no build before the rename (operator ruling
> rr-root-keychain-name-1, 2026-11-15), its second change included.
> **Filed:** 2026-11-15 — rr-docs-lane-e, on the operator's ruling rr-root-keychain-name-1;
> number assigned by proxenos-cf
> **Fixed:** PR #1085 (2026-12-25) — shipped ios/ProxenosRoot/ProxenosRoot/SecureEnclaveSigner.swift::service; deviation the guard admits the new name in every Swift file but Subscription.swift, so it no longer notices the production bundle id written there; pin ios/tools/test-assert-bounded-egress.sh::M81; run 20261226-002635Z-25524-000000 VIOLATED; applies when always

Anchors: origin/main `48921a8b`. The beta branch is in main since #759.

## What was owed

**Two changes, both made:** the first in PR #1079, the second in PR #1085.

Before it, LLM Root's two builds (production and beta) found their stored items through one hard-coded
keychain service string, `systems.proxenos.ProxenosRoot`
(`ios/ProxenosRoot/ProxenosRoot/SecureEnclaveSigner.swift:74` and
`ios/ProxenosRoot/ProxenosRoot/Baseline.swift:329` at the anchor). It named **four** items: the root
key's encrypted blob, the baseline, its anchor and the restore witness. The string did not come from
the product name, the target or the bundle id, so renaming those left it alone.

The operator chose the new string and the method on 2026-12-24 (rr-operator-root-keychain-2):
`systems.proxenos.Root` in both builds, and a one-time move inside the app.

1. **Made.** The first change renames the four items in place, one by one, the key last. It tries
   again as long as no key is under the new string, and it stops with an error at a record held under
   both. A key already under the new string is used as it is.
2. **Made.** Every device that used the old name has moved. The second change takes the moving
   code out, before an outside tester gets a build. That is `oldService`, `moveItems`, `holds`, the
   move and the second read in `loadBlob` and the `underBothNames` error in
   `SecureEnclaveSigner.swift`, the second try at the top of `importRequest` in `ContentView.swift`
   (the comment and the line with which an import looks for the root STAY: they put a keychain read
   that failed at launch right again),
   `KeychainMoveTests.swift`, and the old string in the guard's stray-literal check. The guard also
   needs an entry for the new content of `SecureEnclaveSigner.swift`. The exact lines of the guarded
   files and of the guard are approved (rr-operator-root-keychain-3 to -5).

## Constraints on the change

- Both files are guarded: `ios/tools/assert-bounded-egress.sh` lists them among the signing files
  whose bytes are its claim (`SIGNING_FILES`, `:98-112` at the anchor), and its stray-literal check
  (`:787-793` at the anchor) admits no other `systems.proxenos.` literal than the keychain string
  outside the purchase code. Between the two changes it admitted both strings; now the new one alone.
  Any edit is a plan by name with its exact lines (rr-compose-q3-1), and the guard's
  allowance changes with the string.
- A build that does not see the old items offers to create a root. It makes none by itself: signing
  and the purchase bind are blocked until the button is pressed. A press makes a second root beside
  the old one. The same holds for an older build put back after the move.
- A backup made before the move brings the key and the two signing records back under the old string
  (the restore witness is in no backup), which no current build reads: the app then shows no root and
  no restore warning. In the drill of 2026-09-30 a root restored through Finder could not sign either,
  so such a device is paired again.

## Proof

Panoptest runs at `fae062293ca9e82828233211bf90b983315baec0`; each splice is a
patch, applied, run and taken out again.

| Pin | As it is | Splice | With the splice |
|---|---|---|---|
| the guard's case M81 (suite `bounded-egress-table`) | `20261226-002102Z-59129-000000` MET | the old string admitted again | `20261226-002635Z-25524-000000` VIOLATED, M81 the one missed case |
| `theKeyAndItsRecordsAreFoundUnderOneName` | `20261226-001034Z-58701-000000` | the records looked for under another name | `20261226-001330Z-78573-000000` |
| the same | the same | the key looked for under another name | `20261226-001408Z-81307-000000` |
| `anImportFindsARootThatTheLaunchDidNot` | `20261226-001129Z-67021-000000` | the import does not look | `20261226-001446Z-84030-000000` |
| `anImportNeverTurnsRootExistsOff` | `20261226-001214Z-74163-000000` | the state set from the look, on or off | `20261226-001524Z-86575-000000` |
| `anImportFindsNoRootWhereThereIsNone` | `20261226-001251Z-76329-000000` | the state turned on without a look | `20261226-001603Z-89409-000000` |

The tests are in `KeychainNamesTests.swift`, suite `discriminate-ios`, one test for each run. There a
passing test reads VIOLATED (all four controls) and a caught splice MET (all five). The first test covers
reads, not writes.

## Related

- Operator rulings rr-root-keychain-name-1 and rr-operator-root-keychain-2 to -5.
- `docs/future/0173` asks to be looked at with the next change to the signing files. It stays after
  1.0 (rr-recheck-gates-2) and is not part of this change.
