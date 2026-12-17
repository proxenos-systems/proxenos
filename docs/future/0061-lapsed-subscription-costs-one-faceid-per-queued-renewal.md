# future/0061 — a lapsed subscription costs one Face ID prompt per queued renewal on next launch

> **Status:** Resolved
> **Kind:** defect
> **Severity:** minor
> **Blocking:** **Gate BETA** of the release-readiness PRD
> (docs/prds/release-readiness/README.md, hoisted 2026-10-06). Was recorded as
> not blocking any release (no data or entitlement is at risk, the storm is
> finite), but it is alarming to sit through and reads as a payment failure.
> Reachable whenever a subscription renews (or lapses) while Proxenos Root is
> not running, which is the normal case: renewals arrive monthly and the app is
> opened rarely.
> **Resolved:** release-readiness W2b (2026-11-18) — R2's fix held on TestFlight
> build 4623: three queued renewals, one biometric prompt, one bind; close text
> in the PRD, §Close texts, 2026-12-12 block.

Observed live at byzantion/10.6b (2026-08-06) on the sandbox rehearsal app,
where the accelerated clock (a "month" every 5 minutes) compressed a year of
renewals into an hour and made the effect obvious: opening the app produced
**11 Face ID prompts in a 24-second burst**, one every ~2.7 seconds.

**Progress (2026-10-12):** the cheaper partial below is implemented in
release-readiness R2 (PR #609): `SubscriptionStore.handle` binds only the newest
verified transaction of a lineage and finishes the older ones unbound. CI pins
the ordering only; the StoreKit reads are hand-proved. Stays Open until the
device renewal check at W2 step 5 (H4).

**Resolved (2026-12-12):** the device read ran at W2b's second sitting
(2026-11-18) on TestFlight build 4623. Three renewals were queued, and the read
gave one prompt and one bind (rr-w2b-0061-verdicts-1; the close text is in the
release-readiness PRD, §Close texts). Two words in this file read differently
on that build. "On next launch": the queued renewals are delivered at the first
visit to the Relay subscription page after a launch, not at the launch itself
(`owed/release-readiness/t14/01`). "Face ID": the prompt is the device's
biometric, which was Touch ID on the device used.

## The mechanism

`Subscription.swift::handle` binds a transaction and only then finishes it:

```swift
try await bind(jws: result.jwsRepresentation)
entitledUntil = transaction.expirationDate
await transaction.finish()
```

That ordering is CORRECT and should not change — an unfinished transaction is
re-delivered, which is exactly the recovery path when a bind fails (the
docstring on `bind` explains why, and it is load-bearing for the rootless-phone
case). But `bind` proves possession by signing a challenge with the mesh root,
and the root is Secure-Enclave-resident, so **every bind costs one Face ID
prompt**.

`Transaction.updates` delivers every transaction left unfinished by an earlier
run. A subscription that renewed N times while the app was closed therefore
queues N transactions, and the next launch spends N prompts binding them — all
of them stale, all of them producing `outcome="updated"` against a row whose
state they cannot change, because every one carries an expiry that has already
passed.

Confirmed against the service: 11 binds, all HTTP 200, all the same-root branch
(zero `rebind_rate_exceeded`, so none of the three rebinds-per-period was
spent). Nothing was harmed; the prompts were pure waste.

## The fix

Skip the signature for a transaction that cannot change the row: if
`transaction.expirationDate` is in the past AND the row is not being repaired,
`finish()` it without binding. The subtlety is that "expired" must not be read
from the device clock alone as a security decision — but it need not be: this is
an OPTIMISATION, and being wrong in the conservative direction (binding anyway)
only costs the prompt we have today. The service remains the authority.

A cheaper partial: bind only the NEWEST queued transaction per subscription and
finish the rest, since the newest strictly dominates for row state.

Worth pairing with a UI affordance either way — a lapsed subscription currently
presents as a silent burst of biometric prompts, with no copy explaining that
the App Store is re-delivering history rather than charging anything.

## Related

- The bind-then-finish ordering and the rootless-phone guard it protects:
  `ios/ProxenosRoot/ProxenosRoot/Subscription.swift::bind`.
- Operator workaround while this is open: ASC → Users and Access → Sandbox
  Testers → **Clear Purchase History** wipes the queued lineage before
  reopening the app. In production there is no such lever, which is the
  argument for fixing it.
