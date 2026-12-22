# owed/release-readiness/t13/91 — two direct simulator runs can share one fresh work dir

> **Status:** Fixed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** cost
> **Blocking:** No (the arbiter's default; not an operator ruling, and the operator may set it): CI
> is not exposed, and it does not block Gate BETA or public release. (kept by rr-owed-bulk-1117-1)
> **Filed:** 2026-11-15 — rr-docs-lane-e, from a finding of #851's third review round (run
> 43558520072), answered there as not changed; number assigned by proxenos-cf
> **Fixed:** PR #992 (2026-12-21) — shipped ios/tools/simulator-tests.sh::claim_err; deviation the table pins the losing side, a run given a dir that already exists, and the race between two runs is not run (rr-ios-plan-2); pin scripts/discriminate-ios-table.sh::EMPTY; run 20261222-023744Z-3151-000000 VIOLATED; applies when a work dir is given

*Severity low is the filer's proposal; the severity is the operator's call, pending.*

Anchors: origin/main `09a8ab52`.

## The gap

`ios/tools/simulator-tests.sh` claims a work dir it was given by checking, then using it: it
runs `mkdir -p "$WORK"`, then refuses unless `ls -A "$WORK"` prints nothing (`:160-162`). Two
direct runs started on the same fresh path can both pass that check before either writes, and
then both write the same derived data, result bundle and verdict into it. Each would read the
other's files as its own, which is what the check exists to prevent: its own contract says a
given work dir "must be absent or empty" because a previous run's bundle, verdict or fixture
would otherwise pass for this run's (`:40-41`). The check has been on main since #545
(`e35346d1`, its first review round).

CI is not exposed. One runner serializes jobs (`scripts/ci-sweep-simulators.sh:10`), and the
`ios` lane passes a per-job path under `$RUNNER_TEMP` (`.github/workflows/ci.yml:3506`). The
exposure is two by-hand runs given the same path at the same time.

## What is owed

The fix is the claim `scripts/discriminate-ios.sh` already uses since `5d4ca249`: a plain
`mkdir` of the work dir itself, which only one caller can win (`scripts/discriminate-ios.sh:107-115`).
It changes the contract from "absent or empty" to "must not exist" for every caller, so the same
change updates each one that hands the script a path:

- the `ios` CI step (`.github/workflows/ci.yml:3506`);
- the vector-regeneration recipe in `crates/proxenos-mesh-cert/tests/vectors/README.md:670`
  (`/tmp/pxfix`);
- the testing skill's line for `simulator-tests.sh [work-dir]`;
- the script's own usage text (`:40-41`).

Close with a test that two runs given one fresh path cannot both claim it, proved to
discriminate.

## Related

- #851 (the discriminate-ios suite, whose third review round found this).

This suite expects a pass, so VIOLATED is the caught splice, here the old "absent or empty" check put back (2 rows fail); the control is run 20261222-023919Z-98791-000000 MET, 76 rows passed. CI's own path needed no change.
