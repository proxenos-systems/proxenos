# owed/release-readiness/t13/98 — the root app's keychain service string is renamed before outside testers get builds

> **Status:** Owed
> **Kind:** deferred-refinement
> **Owed-because:** later-phase
> **Blocking:** Pending: outside testers get no build before the rename (operator ruling
> rr-root-keychain-name-1, 2026-11-15); the method is the operator's, posed by the arbiter.
> **Filed:** 2026-11-15 — rr-docs-lane-e, on the operator's ruling rr-root-keychain-name-1;
> number assigned by proxenos-cf

Anchors: origin/main `09a8ab52` and `release-readiness/beta-2` `23c65fc9`; the two Swift lines read the
same on both. The guard script differs: its line numbers are given for each, and its stray-literal
check exists only on the beta branch.

## What is owed

Both Proxenos Root apps find their root key through one hard-coded keychain service string,
`systems.proxenos.ProxenosRoot` (`ios/ProxenosRoot/ProxenosRoot/SecureEnclaveSigner.swift:74`,
`ios/ProxenosRoot/ProxenosRoot/Baseline.swift:329`). The string does not come from the product
name, the target or the bundle id, so renaming those leaves it alone. Changing the string itself
makes a new build read as having no root.

The string is renamed before outside testers get builds. The method is open:

- re-root both meshes (the house mesh and the iPad test mesh) onto keys stored under the new
  string; or
- a one-time migration in the app from the old service to the new;
- and whether the change rides a test of the recovery flow.

## Constraints on the change

- Both files are guarded: `ios/tools/assert-bounded-egress.sh` lists them among the signing files
  whose bytes are its claim (`SIGNING_FILES`: main `:45-52`, beta `:88-96`), and on the beta branch its
  stray-literal check (`:575-579`) admits this one `systems.proxenos.` literal
  outside the purchase code as the keychain service name. Any edit is a plan by name with its
  exact lines (rr-compose-q3-1), and the guard's allowance changes with the string.
- A build that cannot see the old item creates a new key on first use (`SecureEnclaveSigner.swift`
  `loadOrCreate`, `:39`, on both), so a renamed build installed over the current one would show a second root
  beside the old one unless the method handles it.

## Related

- Operator ruling rr-root-keychain-name-1 (the rulings ledger fragment).
