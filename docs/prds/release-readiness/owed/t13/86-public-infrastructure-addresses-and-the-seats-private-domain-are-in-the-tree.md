# owed/release-readiness/t13/86 — public-infrastructure addresses and the seats' private domain are in the tree

> **Status:** Fixed
> **Kind:** hardening
> **Owed-because:** later-phase
> **Blocking:** PRD REL-2 (the repository going public), beside its scrub commit and RFC1918 lint.
> Not a Gate BETA criterion; does not gate W3.
> **Filed:** 2026-11-15 — proxenos-cf, from the operator's ruling rr-addr-check-4 of 2026-11-12;
> number assigned by proxenos-cf
> **Fixed:** PR #901, at e7df39a83283cf865ec9736724ad8f3dfd49414b (2026-12-06) — the scrub replaced each (A) and (B) literal in the tree's code and docs with a name or a placeholder; the files that keep one are listed in `scripts/private-value-exceptions.tsv`, each pinned by count and sha256 (an unlisted hit, a count up or down, or a same-count swap is refused). At the scrub head, and again on a scratch clone of it with this close applied: `--local-tree`, with the local denylist present, ok: 6337 tracked paths, 9 entries, 38 hits excepted in 11 listed files; tree mode ok: the private domain on 101 excepted lines in 13 listed files. After main's merge, at 101f8c23e2fa3f57cf92d4712cd8c02d72e77e8d (2026-12-12): `--local-tree` printed "ok: no denylisted address in 6631 tracked path(s) (9 denylist entries; 38 excepted in 11 listed file(s))"; the tree mode printed "ok: no new private-address literal; 419 grandfathered in 26 allow-listed file(s); the private domain on 101 excepted line(s) in 13 listed file(s)". Deviation: the item asks for zero hits; under the operator's narrowing (rr-scrub-scope-1) evidence (transcripts, results records, an ADR's evidence folder) stays as captured, but for the edits the project's checks require (the private-domain edits the tree mode requires, and the twelve files whose denylisted lines the commit hook refuses to re-add, rr-scrub-restore-hook-1); the listed files keep theirs, the (A) rows under rr-classa-keep-pinned-1 and the (B) rows under rr-classb-plain-text-1; (C) stays allow-listed, held by its evidence validator; history is not rewritten (REL-10). Proved to discriminate by the cited batch at that head, suite `private-address-self-test`: control `20261207-063348Z-6116-000000` MET, 0 of 284 rows failed; F1 (`--local-tree` reads no denylisted hit) `20261207-063413Z-10220-000000` VIOLATED, 21 failed; F2 (the domain never matches) `20261207-063427Z-13581-000000` VIOLATED, 24 failed before the self-test stops on a `KeyError`; the exception file's rules, each VIOLATED: F3 (a count that falls passes) `20261207-063423Z-12109-000000` 4 failed, F4 (a count that rises passes) `20261207-063353Z-6892-000000` 3, F5 (the sha256 unchecked) `20261207-063418Z-11132-000000` 4, F6 (a path listed twice kept) `20261207-063358Z-7680-000000` 1; and the tree read: F7 (no symlink target read) `20261207-063408Z-9430-000000` VIOLATED, 4 failed; every failing row as predicted. Not covered: (A) is read only where the denylist is (CI holds none), and an IPv6 form that embeds an IPv4 address, other than the IPv4-mapped form, is not read (the script's header names it). Class (D), added after that head (rr-759-r14-3), closed at the commit that carries this sentence (2026-12-12): the sandbox rehearsal's name-shaped App Store ids, a family of six tokens that share one name-shaped prefix (the two the (D) bullet names and four more: product ids and other spellings), were replaced in live prose with `<rehearsal-bundle-id>`, `<rehearsal-monthly-product-id>` and `<rehearsal-product-ids>`; no value is written here. A one-time search at that head, not a standing lint, read every tracked file's bytes (6631 paths) and every tracked `.jws` file's decoded payloads: no family token outside the held set. Deviation: the item asks for zero hits and the pick said every file; under the operator's pick rr-901-classd-picks-1 the held set keeps them as captured: the seven Apple-signed fixtures `ee/crates/proxenos-entitlementd/tests/fixtures/appstore/*.jws` (25 in their decoded payloads; Apple's signature pins them), `ee/crates/proxenos-entitlementd/tests/entitlementd.rs` (3; its literals must equal the fixtures'), and five closed byzantion records: `docs/prds/byzantion/results/M10.5b.jsonl` (5) and the transcripts `M10.5.1-entitlementd.log` (3), `M10.5b-capture.log` (1), `M10.6a-controls.log` (3) and `M10.6a-deploy.log` (3). The same search, on a throwaway clone with one id and one prefix-form token planted, named exactly the two planted files.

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

(A) and (B) closed at the scrub head, (D) at the commit that carries its sentence: the Fixed line above.

## Related

- PRD REL-2 and REL-10.
- The operator's home subnet switch (REL-2's re-number), after W3's cutoff (rr-subnet-1).
