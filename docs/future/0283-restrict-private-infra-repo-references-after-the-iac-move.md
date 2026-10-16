# future/0283 — Restrict private-infra repo references, and move the denylist populator, when the infra repo moves

> **Status:** Open
> **Kind:** deferred-feature
> **Blocking:** not blocking; triggered by the move of the operator's
> infrastructure code into its own `proxenos-iac` repository.
> **First flagged:** the operator, 2026-10-15, ruling on release-readiness
> T9's questions Q3 and Q6; filed by the T9 builder.
> **Owner:** founder
> **Related:** `scripts/check-private-addresses.py` (the private-address
> ratchet), `docs/release-engineering-followups.md` (the homelab-exposure
> item and its go-forward rules), `docs/prds/release-readiness/README.md`
> REL-2.

## The decision (operator, 2026-10-15, paraphrased)

The go-forward rules name three things: no IP literals, hosts by name only,
and no private-repo references. T9 enforces the first two only for private
address ranges, and leaves two pieces to the infra move:

1. **Private-repo references.** The tree names the operator's current private
   infrastructure repository in 9 files. Those references are updated when
   the infrastructure moves into `proxenos-iac`. After that, the old name is
   restricted the way the address lint restricts private ranges: a ratchet
   that refuses a new occurrence. The check's pattern table is built so that
   is one added entry.
2. **The public-address denylist populator.** The commit-msg and pre-push
   hooks read a LOCAL, untracked denylist of public infrastructure addresses
   (the relay's, among others), because a tracked list would publish them.
   The tool that fills it from the hosting provider's API lives in the
   infrastructure repository, never here (infra stays opaque to this repo).
   It moves to `proxenos-iac` with the rest.

## Until then

- No hook refuses a public infrastructure address on a machine without the
  denylist file. Both hooks print a note on every run where it is missing.
  The file is created by hand on each machine that commits.
- New references to the private repository are not refused.

## Done when

The references are updated, the old name is a refused pattern with its own
self-test rows, and the populator runs from `proxenos-iac`.
