# owed/release-readiness/t1/01 — W3's validation does not exercise record (a) under the new uuids
> **Status:** Owed
> **Kind:** deferred-refinement
> **Owed-because:** second-opinion
> **Filed:** 2026-10-26 — PR #764's delta review (the re-root runbook refresh), rr-reroot-runbook builder

## The gap

W3's signing 2 carries gortyn/phase-8's standing record (a)
`ssh-signing-mjolnir-github-1` onto the new root: mjolnir's phase-8 key,
signing for requester mac-dev only, until 2026-12-20
(`../../../gortyn/results/M8-fleet-ops.md` §The records). The re-root
runbook's §9 cross-seat checks (`../../reroot-runbook.md`) exercise SSH
admission, agent forwarding through the pairs §8 step 6 re-arms, a
standing-grant sandbox use on mac-dev and mesh inference. None of them makes
mac-dev ask mjolnir to sign under record (a). So a fault in that record's
rebinding onto the new uuids (requester, seat) would go unseen until its
first real use.

Bounds: record (a) is carried byte-for-byte except for the uuid rewrite and
the `-r1` id, and the offline checks (§7 step 5's `verify_grant_set` per
new uuid) see it. What is unexercised is the live path: mac-dev's request,
mjolnir's `serve_agent` tenant, one served signature. W3 does not re-arm
mjolnir's host door and drops its dialer and requester records (operator,
2026-10-26), so this record is mjolnir's only signing path after W3.

## Candidate fixes

- Add a §9 line: one served sign by mjolnir's phase-8 key, requested from
  mac-dev under record (a), in gortyn/8.5 L3's shape
  (`../../../gortyn/results/M8.5-real-fleet.md`). It needs a GitHub
  deploy key for the phase-8 key again: L3's, on a scratch repository, was
  deleted at its close-out.
- Or accept the offline verification for W3 and exercise the path at its
  first real use, recorded.
