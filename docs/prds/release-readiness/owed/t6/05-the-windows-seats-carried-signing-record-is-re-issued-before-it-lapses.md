# owed/release-readiness/t6/05 — the Windows seat's carried signing record is re-issued before it lapses, with one served signature

> **Status:** Fixed
> **Kind:** deferred-refinement
> **Owed-because:** later-phase
> **Blocking:** Due before 2026-12-20, when the record lapses; it is the Windows seat's only
> signing path (operator ruling rr-r6-t1-01-1, 2026-11-15).
> **Filed:** 2026-11-15 — rr-docs-lane-e, on the operator's ruling rr-r6-t1-01-1 (the fate of owed
> t1/01); number assigned by proxenos-cf
> **Fixed:** the standing-grant ceremony (2026-12-11) — Shipped: record (a) re-issued as
> `ssh-signing-mjolnir-github-1-r2` with the rest of the standing set (grant seq 2, signed 2026-12-11;
> carried byte-identical into seq 3 the same day; ends 2027-03-11), and one served signature under it in
> gortyn/8.5 L3 arm (1)'s shape: a mac-dev sandbox authenticated to GitHub with mjolnir's phase-8 key
> through the agent forward. Deviation: three, each recorded in rr-934-review1-triage-1. K_U was
> dropped by ruling, not renewed; the hosted-fallback record was widened in a second signing (seq 3)
> the same sitting; the signature was served at seq 2 and not repeated at seq 3 (ruled; the record's
> bytes did not change). Proof: mjolnir's `grant.allowed` naming the re-issued id (`advisory: false`,
> requester mac-dev) beside the served `agent.request`, joined to mac-dev's row on `correlation_id`;
> the offline verify of both signed sets. A ceremony leaves no test: the evidence is the private
> observed record of 2026-12-11, cited, not copied.

## What is owed

W3's second signing carried gortyn/phase-8's standing record (a), `ssh-signing-mjolnir-github-1`
(mjolnir's phase-8 key, signing for requester mac-dev only), onto the new root under new ids,
with its window unchanged: it runs to 2026-12-20 (the re-root runbook §7; W3's record: the
standing set carried under new ids). It was verified offline only. No live signature served under
the new ids is recorded, and it is mjolnir's only signing path after W3 (owed t1/01, on
`release-readiness/beta-2`).

The operator accepted the offline verification for W3 with that residual stated, and folded one
served signature into the standing-grant re-mint owed before 2026-12-20 (rr-r6-t1-01-1). So:

1. Re-issue record (a), with the rest of the carried standing set, before 2026-12-20.
2. In the same ceremony, one served signature by mjolnir's phase-8 key, requested from mac-dev
   under the re-issued record, in gortyn/8.5 L3's shape; t1/01 notes it needs a deploy key for
   that key on a scratch repository again.

Until then, a fault in the record's rebinding shows as a refused signature at its first use.

## Related

- `owed/release-readiness/t1/01` (on `release-readiness/beta-2`): the unexercised live path.
- Operator ruling rr-r6-t1-01-1 (its ledger row rides the release-readiness review's own fragment).
