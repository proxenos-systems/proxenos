# owed/release-readiness/t9/122 — The quote check finds an owed id in any track, so a reference to the wrong track reads FOUND

> **Status:** Owed
> **Kind:** defect
> **Severity:** minor
> **Owed-because:** cost
> **Blocking:** No (the arbiter's triage, rr-text-forms-r2-triage-1).
> **Filed:** 2026-12-06 — chore/text-forms local review round 2

## The gap

`scripts/check-change-text.py` reads an owed reference by its phase and number only: `OWED_RX` drops any
track prefix, and the lookup matches `/owed/<phase>/<NN>-*.md` under every track. A text that cites
`owed/byzantion/phase-8/06` while only `gortyn/phase-8/06` exists reads FOUND, so row r3, which FAILs on a
missing owed id, passes a reference to the wrong track.

## Bounds

A false PASS only, never a false FAIL. The code predates chore/text-forms; the short `rr/t9/NN` spelling
names release-readiness without its full track name, so a track check needs that mapping.

## Candidate fix

Capture the track prefix in `OWED_RX`; when present, match only `docs/prds/<track>/owed/<phase>/`, with `rr`
read as `release-readiness`. A self-test case with the right phase and number under the wrong track, and its
control.
