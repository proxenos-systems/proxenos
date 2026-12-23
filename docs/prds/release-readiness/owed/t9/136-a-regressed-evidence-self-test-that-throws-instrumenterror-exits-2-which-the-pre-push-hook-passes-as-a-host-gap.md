# owed/release-readiness/t9/136 — A regressed evidence self-test that throws InstrumentError exits 2, which the pre-push hook passes as a host gap

> **Status:** Owed
> **Kind:** limitation
> **Owed-because:** cost
> **Blocking:** None (operator, 2026-12-22)
> **Filed:** 2026-12-14 — PR #942's /review round 1, finding 2; number assigned by the orchestrator

## The gap

`tools/evidence/evidence.mjs` maps an uncaught `InstrumentError` to exit 2 (its `isMain` block), and
`.githooks/pre-push` runs `evidence.mjs --self-test && evidence.mjs validate` and reads exit 2 as
"SKIPPED the evidence check … an instrument gap on this host", letting the push through. The code
under test throws `InstrumentError` when it judges the host unable to measure (14 sites: a shallow
clone, a failed git command, a filesystem it refuses). A change that makes one of those paths fire
on the self-test's hermetic fixture, where it never should, is a regression the self-test would
catch, yet it exits 2 and the pre-push hook skips instead of blocking. CI fails the step either way
(any nonzero exit), so the gap is the local hook only. It predates #942: #942 kept every exit code,
and gave the fixture's own faults a `FixtureError` that exits 1 so they still block.

## Bounds

- Local pre-push only; CI's docs-tracker steps fail on exit 2.
- Under panoptest, `discriminate-evidence` reads such a run as `instrument_error`, never MET (the
  testing skill says so): a pin on those paths needs another proof.

## Candidate fix

In `--self-test` mode only, an uncaught `InstrumentError` exits 1, since the fixture is hermetic and
no host gap should reach it; `validate` and the other commands keep exit 2. The cost: a real host
gap during the hook's self-test (an unsupported filesystem under the temp dir) would then block a
push instead of skipping it.
