# owed/release-readiness/t13/98 — the root app's keychain service string is renamed before outside testers get builds

> **Status:** Owed
> **Kind:** deferred-refinement
> **Owed-because:** later-phase
> **Blocking:** Pending: outside testers get no build before the rename (operator ruling
> rr-root-keychain-name-1, 2026-11-15), its second change included.
> **Filed:** 2026-11-15 — rr-docs-lane-e, on the operator's ruling rr-root-keychain-name-1;
> number assigned by proxenos-cf

Anchors: origin/main `48921a8b`. The beta branch is in main since #759.

## What is owed

**The second change below.** The first is made (`ccca3a9f`).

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
2. **Owed.** Once every device that used the old string has moved, a second change takes the moving
   code out, before an outside tester gets a build. That is `oldService`, `moveItems`, `holds`, the
   move and the second read in `loadBlob` and the `underBothNames` error in
   `SecureEnclaveSigner.swift`, the second try at the top of `importRequest` in `ContentView.swift`,
   `KeychainMoveTests.swift`, and the old string in the guard's stray-literal check. The guard also
   needs an entry for the new content of `SecureEnclaveSigner.swift`. The exact lines of the guarded
   files and of the guard are approved (rr-operator-root-keychain-3).

## Constraints on the change

- Both files are guarded: `ios/tools/assert-bounded-egress.sh` lists them among the signing files
  whose bytes are its claim (`SIGNING_FILES`, `:98-112` at the anchor), and its stray-literal check
  (`:787-793` at the anchor) admits no other `systems.proxenos.` literal than the keychain string
  outside the purchase code. Since the first change it admits both strings, until the second takes the
  old one out. Any edit is a plan by name with its exact lines (rr-compose-q3-1), and the guard's
  allowance changes with the string.
- A build that does not see the old items offers to create a root. It makes none by itself: signing
  and the purchase bind are blocked until the button is pressed. A press makes a second root beside
  the old one. The same holds for an older build put back after the move.

## Related

- Operator rulings rr-root-keychain-name-1 and rr-operator-root-keychain-2.
- `docs/future/0173` asks to be looked at with the next change to the signing files. It stays after
  1.0 (rr-recheck-gates-2) and is not part of this change.
