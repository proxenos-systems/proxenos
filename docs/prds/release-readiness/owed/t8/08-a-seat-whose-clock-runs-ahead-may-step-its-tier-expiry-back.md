# owed/release-readiness/t8/08 — a seat whose clock runs ahead may step its relay tier expiry back at each refresh

> **Status:** Owed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** cost
> **Blocking:** Pending: the operator's, after a trace of the refresh scheduling (arbiter ruling
> rr-r6-w3-gaps-1, 2026-11-15).
> **Filed:** 2026-11-15 — rr-docs-lane-e, from W3's sixth recorded gap (the house re-root,
> 2026-11-13 and 14), on rr-r6-w3-gaps-1; number assigned by proxenos-cf

*Severity low is the filer's proposal; the severity is the operator's call, pending.*

## What was seen

W3's next-day reads recorded each seat's relay `tier_expiry` before and after its scheduled
voucher refresh. On the Windows seat, whose clock ran about six seconds ahead of the entitlement
service, the expiry after the refresh trailed its logged refresh time by about six seconds on both
days, so a one-day refresh moved the expiry by one day less five seconds (W3's record, the D+1
table and its notes). The other two seats moved by a day within two seconds.

W3's reading, from the three seats' figures and not from the code: a seat whose clock runs ahead
steps its `tier_expiry` back by its offset at each scheduled refresh.

## A first read (a read, not a trace)

The release-readiness review session read the code at `release-readiness/beta-2` `23c65fc9` (the
three files below are the same on main `09a8ab52`):

- The seat's displayed tier expiry is the cached voucher's own `expires_at_unix`, decoded without
  verification and used for display only (`crates/proxenos-mesh/src/supervisor.rs:1907-1922`;
  the decode at `:1986-1988`). The seat's clock enters only its own judgment of whether that
  expiry has passed.
- The entitlement service sets the expiry from its own clock
  (`ee/crates/proxenos-entitlementd/src/routes.rs:450`, `:515-520`), as the earlier of now plus
  the voucher validity and the subscription's period end plus a grace (`voucher_expiry`,
  `:81-87`); the signer stamps what it is given (`ee/crates/proxenos-entitlementd/src/signer.rs`
  `:68-77`, `:144-160`).
- One benign reading fits W3's figures: a seat whose clock runs ahead refreshes earlier in real
  time, so each new voucher is issued, and expires, earlier by the offset. That holds while the
  validity ceiling binds, not when the period-end cap does. It is not verified.
- The relay judges expiry on its own clock (`crates/proxenos-mesh-cert/src/voucher.rs:641-643`,
  reached from `verify_voucher` at `:513-518`); its forward-skew allowance covers the issue time
  only (`:638-640`). So a seat whose clock runs ahead judges its voucher expired before the relay
  does, the safe direction for display. The harmful case is more likely a seat whose clock runs
  behind, holding a voucher it believes valid that the relay already rejects.

## What is not known

- Whether the refresh scheduling (the scheduled refresh, and the forced refresh at
  `supervisor.rs:1273`, `:1962-1967`, located but not read) refreshes such a seat in time, or the
  figures have another cause: nothing has traced it in the code.
- Whether the step accumulates over refreshes or stays one offset behind.

## What is owed

A trace of the refresh scheduling against the figures and the case above. Who owes it is
unassigned: the coordinator assigns it. The Blocking line and any fix follow the trace (the
operator's).

## Related

- `owed/release-readiness/t13/88`: a Mac seat's daily refresh counts awake time only (the same
  loop).
- Arbiter ruling rr-r6-w3-gaps-1 (the rulings ledger fragment).
