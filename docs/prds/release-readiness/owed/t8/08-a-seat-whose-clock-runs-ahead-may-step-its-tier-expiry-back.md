# owed/release-readiness/t8/08 — a seat whose clock runs ahead may step its relay tier expiry back at each refresh

> **Status:** Accepted
> **Kind:** defect
> **Severity:** low
> **Owed-because:** cost
> **Blocking:** None. It was pending, until the refresh scheduling was traced (rr-r6-w3-gaps-1).
> **Filed:** 2026-11-15 — rr-docs-lane-e, from W3's sixth recorded gap (the house re-root,
> 2026-11-13 and 14), on rr-r6-w3-gaps-1; number assigned by proxenos-cf
> **Accepted:** this item, "The trace" (2026-12-30) — the operator's decision, 2026-12-30
> (rr-operator-3649): the refresh timer counts elapsed time and never reads the seat's clock, and
> the service sets the expiry; a seat's timer may run some seconds a day fast or slow, which moves
> the hour of the refresh; each new voucher still gets its full term from the service's clock

*Severity low is the filer's proposal.*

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

## The trace

Read at main `3c967109`, 2026-12-30; nothing was run.

- **The seat's clock is not in the schedule.** `refresh_task`
  (`crates/proxenos-daemon/src/entitlement.rs`) fetches once at each start, if the seat uses a
  managed relay, and then waits `refresh_secs`, or at most an hour after a service that it could
  not reach, with `tokio::time::sleep`, which counts elapsed time (on macOS, and by reading on
  Linux, only while the machine is awake, t13/88). On Windows that is the performance counter
  (Rust 1.98.0, `library/std/src/sys/time/windows.rs:31`), "completely independent of the system
  time and UTC" (Microsoft, "Acquiring high-resolution time stamps").
- **A refresh out of turn** is set off by a relay's refusal (`force_entitlement_refresh`,
  `crates/proxenos-mesh/src/supervisor.rs`), not by the time. So a seat whose clock runs steadily
  behind is refreshed like any other. A clock that is set back can hold a forced refresh up
  (t13/88).
- **The six seconds** on both days are two clocks read side by side: the log line carries the seat's
  time, the voucher the service's. A steady offset moves nothing. This replaces W3's reading and
  the benign reading above.
- **The day less five seconds** fits a timer that runs about 58 millionths fast.
  Microsoft's page names 30 to 50 as typical for such a crystal and up to 500 as rare. That this was
  the cause on that seat is not shown. The Windows seat of the test mesh moved by a day and one
  second (`reroot-runbook.md` §15).
- **It does not add up to a loss.** The hour of the refresh moves by some seconds a day; each voucher
  is issued anew for its full term: 7 days, or less where the paid period and its 48 hours of
  grace end earlier.

## Related

- `owed/release-readiness/t13/88`: a Mac seat's daily refresh counts awake time only (the same
  loop).
- Arbiter ruling rr-r6-w3-gaps-1 (the rulings ledger fragment).
