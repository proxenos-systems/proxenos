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
  its Act 185 of 2026 (HB 977, Section 6).
- **Until the phone holds a root**, the app opens only if no check is required, if Apple cannot say
  so, if Apple reports 18 or older, or if Apple cannot give an age. It stays closed if Apple reports
  an age under 18 or a network fault, or if the person declines. After an age under 18, or after
  declining, only 18 or older opens it. An error to one of two questions that were open at once does
  not open it either. A phone with a root is never asked, so that its owner can always remove a
  stolen machine. A phone whose keychain cannot say whether a root is there is not asked either, and
  the app opens: the root may be there.
- **The App Store age rating is overridden to 18+.**

## What is built

`ios/ProxenosRoot/ProxenosRoot/AgeCheck.swift` holds the check and its one screen. `AgeGate` stands
in front of the app, with one `AgeCheck` for all windows. Every configuration of the app has Apple's
Declared Age Range capability, and `ios/tools/archive.sh` refuses an archive without it. The limit of
5 seconds runs only while the app is in front of the person.

Two of Apple's errors, the network fault and the introduction declined, are known only from the SDK
of iOS 27 on. A build with an older one takes them for "cannot give an age" and opens, so
`archive.sh` refuses it, and the code itself refuses a Beta or Release build by an older Xcode. CI
makes a Debug build with the SDK of iOS 26.5 today: it does not compile those lines, which stand
inside `#if compiler(>=6.4)`. The `#if` goes once CI's machine has Xcode 27. CI still checks neither
error then, because its simulator runs iOS 26.5: until CI also runs the age tests on iOS 27, they are
run there by hand.

In the iOS 26.5 simulator, without the capability, Apple's query whether a check is required gave no
answer (20 seconds, and 18 minutes in another try). The app then opens after the limit. With the
capability and without an Apple account, the simulators of iOS 26.5 and 27.0 say at once that a
check is required. They do not show the question for the age, and give the error `notAvailable`.
The app then opens.

## What is left

1. One attended run on a device that holds no real root, before the change that switches the check on
   merges: Apple's sandbox answers; the time from the start to the open app; the app left at the
   start and opened again; a second window while Apple's question is on the screen, and that question
   left or swiped away; the app without a network; and that a root made by a build without the
   capability still signs in a build with it. If the device gives no answer either, or if declining to
   share opens the app, the change does not merge. No build with the capability goes over a real root
   before that.
2. At the App Store submission: the age rating, and a privacy policy that says the app asks Apple for
   the age range and keeps no answer (drafted 2026-12-28, for counsel under
   `owed/release-readiness/t13/71`).

## Bounds

- The premise that TestFlight is outside SB 2420 is unconfirmed until counsel's review
  (`owed/release-readiness/t13/71`). Counsel is also asked whether a check until the root exists is
  enough, given Texas' "each user" and California's request at launch; whether asking at each start
  until then is too often, since Louisiana's R.S. 51:1773(B) limits such requests; and whether
  starting the relay sale is a "significant change" that needs a notice in the app
  (`owed/release-readiness/t14/09`).
- Somebody under 18 who sets the app up while Apple cannot answer is not asked again. Signing out of
  the Apple account first is one way there. Starting the app without a network may be another, on
  every iOS version: Apple may then not say that a check is required. Before iOS 27, which has no
  error of its own for a network fault or for declining at Apple's introduction, those two may be
  others. A restart forgets an age under 18 and a decline, since no answer is stored.
- The dates are as of 2026-12-28. Re-check them at the App Store submission.
