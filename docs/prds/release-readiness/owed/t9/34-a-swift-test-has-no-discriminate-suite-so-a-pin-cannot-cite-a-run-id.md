# owed/release-readiness/t9/34 — a Swift test has no discriminate suite, so its pin cannot cite a run id
> **Status:** Fixed
> **Kind:** hardening
> **Owed-because:** cost
> **Gate:** none ruled
> **Filed:** 2026-11-09 — PR #828, by the operator ruling rr-ios-subscription-period-2 (arbiter tab, 14:02-14:03 PST); number assigned by proxenos-cf
> **Fixed:** PR #851 (2026-11-14) and PR #942 (2026-12-15) — shipped: #851 the `discriminate-ios`
> suite (`scripts/discriminate-ios.sh`, one `-only-testing:` identifier through `simulator-tests.sh`)
> and its table `discriminate-ios-table`; #942 its verdict's counts through panoptest's `declared`
> parser (e4a33136); deviation: an instrument fault exits 3 with no counts, which panoptest reads as
> `instrument_error`, instead of the candidate fix's self-kill; pins, one cited batch at b78287ca with
> its predictions frozen first: `ProxenosRootTests/PeriodTextTests/aPaidOfferGetsNoLineSoItIsNeverCalledFree()`
> under a splice that drops `PeriodText.introLine`'s free-trial guard, `20261215-103117Z-28820-000000`
> MET 1 run, 1 failed, and its control `20261215-103152Z-31078-000000` VIOLATED 1 run, 0 failed; the
> whole run `ios-simulator` `20261215-103226Z-32951-000000` MET 248 run, 0 failed

## The gap

CLAUDE.md says a pin is "proved to discriminate" by a panoptest run, cited by run id. No panoptest
suite runs a Swift test: the `discriminate` family (`discriminate`, `discriminate-ignored`,
`discriminate-package`, `discriminate-spike`) is nextest-only, and `discriminate-doc` is a cargo
doctest runner. The iOS tests run only through `ios/tools/simulator-tests.sh` (CI's `ios` lane).

So the six splices that #828 used for `PeriodTextTests` could not cite a run id. They are patches
`git apply`'d to the tree and run through `simulator-tests.sh`, each run's failing test names and
counts saved to a gitignored directory of the builder's worktree. The operator
accepted that form for #828 (rr-ios-subscription-period-2) and ruled this item.

## Bounds

- It affects every iOS pin that wants a discrimination proof; #828's is the one the filer knows of
  (not searched for others).
- The proof exists as saved output in one worktree, not as a panoptest record: nothing durable
  names it after the worktree is cleaned.
- A run of the simulator needs a Mac and the mac-dev lock; a Linux box cannot run it.

## Candidate fix

An in-repo script plus one `panoptest.toml` entry, in the `discriminate-doc` shape: the script takes
one Swift Testing test name as its filter, runs the simulator suite through `simulator-tests.sh`'s
own verdict, exits MET only when at least one test was selected and at least one failed, VIOLATED on
`selected N, failed 0` (the control), and prints an `INSTRUMENT:` line then kills itself on zero
selected or a build that broke, so panoptest records an `instrument_error`. A table suite over the
script's logic, with a fake `xcodebuild`, would follow `discriminate-doc-table`.
