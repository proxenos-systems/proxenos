# owed/release-readiness/t10/04 — A last-signed number at its maximum stops the iOS root app

> **Status:** Owed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** later-phase
> **Blocking:** nothing. Not a release gate: the app stops before it signs, and only a mistyped number or a damaged record gets there.
> **Filed:** 2026-12-16 — the Android root app's S1 session (android-s1), from #955's review, routed by the arbiter; number assigned by the orchestrator

## The gap

The iOS root app computes the next epoch and the next grant sequence as last-signed + 1 with
Swift's plain `+`, which stops the app when the last-signed number is `UInt64.max`. The sites, in
`ios/ProxenosRoot/ProxenosRoot/`: `CeremonyEngine.swift` (preflight, the grant refusals, sign),
`GrantDiff.swift`, `ApprovalCopy.swift` (the status line) and `ContentView.swift` (`pendingEpoch`
and the recovered-records sentence). READ FROM SOURCE; it was not run on iOS.

The number comes from a person typing it in recovery, or from the phone's own record or anchor,
never from a request file. Typing the maximum as the last epoch stops the app when it computes
the sign button's number. Typing one less and signing leaves a record at the maximum, and the app
then stops whenever it shows that record's status.

## Bounds

Nothing wrong is signed: the app stops first. A mesh's real numbers are small, so only a mistake
or a damaged record reaches the maximum. The shared ceremony crate, which the Android root app
will use, has the same plain addition at four places. Its S4 session refuses the number before it
calls them (`docs/prds/android/README.md`, the handoff from S1 to S4).

## Candidate fix

1. Refuse the maximum where the number is typed and where the record is loaded, in words the
   operator approves, and use a checked addition in `sign`, never a wrapping or saturating one.
2. Pin both with iOS test rows: a typed maximum, and a stored record at it.
3. `CeremonyEngine.swift` is a guarded signing file, so this ships with an iOS build and its
   review, with the S3 session's iOS changes or after them.
