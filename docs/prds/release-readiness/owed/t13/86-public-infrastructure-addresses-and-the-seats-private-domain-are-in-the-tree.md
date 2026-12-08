# owed/release-readiness/t13/86 — public-infrastructure addresses and the seats' private domain are in the tree

> **Status:** Owed
> **Kind:** hardening
> **Owed-because:** later-phase
> **Blocking:** PRD REL-2 (the repository going public), beside its scrub commit and RFC1918 lint.
> Not a Gate BETA criterion; does not gate W3.
> **Filed:** 2026-11-15 — proxenos-cf, from the operator's ruling rr-addr-check-4 of 2026-11-12;
> number assigned by proxenos-cf

## The gap

REL-2's scrub and lint cover home (RFC1918) addresses. Two kinds of literal are outside that, and
both are in the tree at HEAD:

- **(A) The production entitlement host's and relays' public IPv4 addresses.** On `main`: 17 files.
  On `release-readiness/beta-2` also: `docs/beta/operator-runbook.md` (34 hits after W2's docs PR)
  and `ee/crates/proxenos-entitlementd/README.md` (12).
- **(B) The seats' private DNS domain.** On `main`: 25 files, 120 hits, about 95 of them in the
  gortyn M4.6 transcripts; the rest in `tools/fleet/README.md`, `fleet.env.example`,
  `tools/fleet/test-mesh.md` (3) and `tools/gortyn-m46/README.md` (1). beta-2 adds
  `docs/beta/operator-runbook.md` (2).
- **(C) One home address in code:** `tools/gortyn-m24/validate-m24-evidence.mjs` hard-codes a
  seat's LAN address. REL-2's RFC1918 lint would catch it; it is listed so the scrub does not miss
  a `.mjs` file.
- **(D) Two personal-name-shaped reverse-DNS identifiers.**
  Two distinct reverse-DNS ids whose labels read as a person's name are in the tree at beta-2
  `65be1f7d`: one in 8 files, the other in 7. `ee/crates/proxenos-entitlementd/README.md` holds
  both, one at its lines 344, 362, 490 and 518, the other at 381 and 458. Neither value is written
  here. The operator added them to this scrub on 2026-12-08 (rr-759-r14-3): each is replaced at
  HEAD in every file before the repo goes public; history is not rewritten. The App Store Connect
  key id and team id in the same file are identifiers, not secrets, and stay public.

The file list with counts (no literals) is in the operator's private notes (W2's public-flip list
of 2026-11-12).

## What is owed

At REL-2's scrub, before the public flip: replace each literal at HEAD with a name or a
placeholder. Fleet seat names stay public; the private domain suffix stays out of new text from
now on, save the address check's own pattern (rr-classb-plain-text-1). History is not
rewritten (REL-10): evidence records pin heads that must stay ancestors.
Close with a lint or search at the scrub head that shows zero hits for (A), (B) and (D), and that
fires on a planted literal.

## Shipped ahead of the scrub (2026-12-04)

- `scripts/check-private-addresses.py --local-tree`: class (A)'s instrument, which the close runs
  at the scrub head with the local denylist present.
- Class (B): the commit-msg and pre-push hooks refuse the private domain on every added line and
  path. The tree mode reads it from the scrub on.
- The plant proof, suite `private-address-self-test` at f7658e16: splice S1 (`c783ff8de4aafeaf`,
  `--local-tree` reads no denylist hit) `20261205-035919Z-91840-000000` VIOLATED, 7 of 189 rows
  failed; splice S2 (`4ff1d3e73f1945c1`, the domain never matches) `20261205-035927Z-95215-000000`
  VIOLATED, 12 of 189 failed; control `20261205-035908Z-86248-000000` MET, 0 of 189 failed.

The item stays Owed: it closes at the scrub head.

## Related

- PRD REL-2 and REL-10.
- The operator's home subnet switch (REL-2's re-number), after W3's cutoff (rr-subnet-1).
