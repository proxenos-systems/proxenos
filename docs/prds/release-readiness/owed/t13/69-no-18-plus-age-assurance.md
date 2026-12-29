# owed/release-readiness/t13/69 — no 18+ age assurance

> **Status:** Owed
> **Kind:** deferred-feature
> **Owed-because:** cost
> **Blocking:** **Gate RELEASE.** Not a line before the first external TestFlight build: external
> TestFlight proceeds on the premise that TestFlight is outside Texas SB 2420, a premise counsel
> is to confirm under `owed/release-readiness/t13/71`, before the product's public launch.
> **Filed:** 2026-11-09 — the rr-owed-filing builder, from the operator's decisions of 2026-11-08 and the arbiter's reading of TestFlight's place that evening; number assigned by proxenos-cf

## What is owed

- **The Declared Age Range check, where a law requires it.** Texas SB 2420 requires it now;
  California from 2027-01-01; Alabama from 2027-01-01, not enforced before its rules; Utah from
  2027-05-06, moved from 2026 by its HB 498 of 2026; Louisiana from 2027-07-01, moved from 2026 by
  its HB 977 of 2026.
- **Until the phone holds a root**, the app opens only if no check is required, if Apple cannot
  say so, or if Apple reports 18 or older. A phone with a root is never asked, so that its owner
  can always remove a stolen machine. A phone whose keychain cannot say whether a root is there is
  not asked either, and the app opens: the root may be there.
- **The App Store age rating is overridden to 18+.**

## What is built

`ios/ProxenosRoot/ProxenosRoot/AgeCheck.swift` holds the check and its one screen. **Nothing
calls it yet**, and LLM Root does not have Apple's Declared Age Range capability.

In the iOS 26.5 simulator, without the capability, Apple's query whether a check is required gave no
answer (20 seconds, and 18 minutes in another try). The app then opens after the check's limit of 5
seconds.

## What is left

1. One change that puts `AgeGate` in front of the app and adds the capability for both app ids,
   with a check in `ios/tools/archive.sh` that refuses an archive without it. All windows of the
   app share one `AgeCheck`: on an iPad, a root made in one window must open the others too.
2. One attended run on an iPhone that holds no real root, before that change merges: Apple's
   sandbox answers; the time from the start to the open app, with the capability and without a
   root; and that a root made by a build without the capability still signs in a build with it.
   If the phone gives no answer either, the change does not merge. No build with the capability
   goes over a real root before that.
3. With that change, two things that the check does not settle yet. The 5 seconds may go on while
   iOS has the app suspended, so somebody who leaves the app at the start and comes back may find it
   open before Apple has answered: only time in front of the person should count, and the attended
   run tries it. And the bounded-egress rule in `docs/architecture/invariants.md`, and criterion 8
   of byzantion/phase-10 by a dated note, have to name Apple's age query, a system query like
   StoreKit's.
4. The age rating, at the App Store submission.

## Bounds

- The premise that TestFlight is outside SB 2420 is unconfirmed until counsel's review
  (`owed/release-readiness/t13/71`). Counsel is also asked whether a check until the root exists is
  enough, given Texas' "each user" and California's request at launch, and whether starting the
  relay sale is a "significant change" that needs a notice in the app
  (`owed/release-readiness/t14/09`).
- Somebody under 18 who sets the app up while Apple cannot answer is not asked again.
- The dates are as of 2026-12-28. Re-check them when the capability is added.
