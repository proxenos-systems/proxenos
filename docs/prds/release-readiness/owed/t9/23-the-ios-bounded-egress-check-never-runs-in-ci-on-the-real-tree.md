# owed/release-readiness/t9/23 — the iOS bounded-egress check never runs in CI on the real tree
> **Status:** Fixed
> **Kind:** hardening
> **Owed-because:** cost
> **Filed:** 2026-10-29 — the release-readiness coordinator's slot B15, by the operator's ruling of 2026-10-26 (cf-egress-check3-1: the W1–W3 phone builds run the check with an explicit beta-2 base, plus this owed item to run it in CI); written up by the t9/23 builder
> **Fixed:** PR #775 (2026-10-29) — CI's `agent-hooks` job runs `ios/tools/assert-bounded-egress.sh` on the real tree, against the event's own base, as its last step (`.github/workflows/ci.yml`); the deviations and the pins stand under "Close text" below

## The gap

`ios/tools/assert-bounded-egress.sh` keeps Proxenos Root's one network exception scoped. It has
five checks:

1. one network-speaking file;
2. no App Transport Security exception;
3. the `SIGNING_FILES` byte-unchanged against a base ref;
4. one immutable entitlement origin per ring;
5. product ids pinned per ring.

Before this item's fix, no CI lane ran it on the real tree. CI's `agent-hooks` job ran only
its mutation harness, `ios/tools/test-assert-bounded-egress.sh`, which exercised checks 4 and 5
on fixture repos. The script's own HONEST LIMIT paragraph gave the reason: check 3 needs a
merge base, and a shallow checkout has none. `docs/architecture/invariants.md` said the same,
"runbook-invoked, not CI-covered".

So a change to `ios/` that widened the app's egress failed nothing on the pull request: a second
networked file, an ATS exception, a second origin, or an edit to a ceremony/signing file. It was
caught only if the author ran the script by hand and pasted its output into the commit body. The
operator's 2026-10-26 ruling covers the W1–W3 phone builds by hand and owes this CI run.

Checks 1, 2, 4 and 5 need no base at all; only check 3 does.

## Bounds

- It is a tripwire for accidental widening, not a sandbox: the script greps for the shape of an
  honest client, and a deliberate evasion stays the reviewer's job (the script's header).
- Measured 2026-10-29 on macOS:
  - the beta-2 tree (a5501249) passes against `origin/release-readiness/beta-2`;
  - main's tree (2ca3eabd) passes its older four-check copy against `origin/main`;
  - the beta-2 tree against `origin/main` fails check 3 on `CeremonyEngine.swift` alone (before
    the script's `APPROVED_CHANGES` entry). That is 55c113b2 (member-cert validity 30 → 90 days),
    the enumerated expected FAIL for the beta → main merge.
- Main has had no `ios/` or entitlement-compose change since its merge base with beta-2
  (d0e88927), so the gap has no exposure on main before that merge.

## Candidate fixes

- **A step in `agent-hooks` that runs the script on the real tree** against each event's own base:
  - a pull request's base tip (`HEAD^1` of the `refs/pull/N/merge` checkout);
  - a merge-queue entry's `base_sha`;
  - a push's before-sha.

  It needs full history for the merge base, and has no path filter, since the run takes seconds.
  It reaches main's required `ci-gate` through `agent-hooks`. This is the shape the t9/23 builder
  was ruled to build (rr-t9-23-1, arbiter PROCEED, 2026-10-29).
- **The beta → main merge's one expected check-3 FAIL** needed an answer before that PR could
  pass. The options were an allow-list of exact, commit-cited signing-file transitions in the
  script, an exemption for that one PR, or an operator-applied label. The operator ruled the
  allow-list (rr-t9-23-2, 2026-10-29), and with it the invariants.md wording (rr-t9-23-3).

## Close text

> 1c1eb84c, 49d11d24, 0993c52e, 828062a4, a937961b, 288ea4d4, #775 (2026-10-29/30) — CI's
> `agent-hooks` job now runs `ios/tools/assert-bounded-egress.sh` on the real tree, as its last
> step (unless the run is cancelled, so no earlier failure skips it). It has full history and runs
> against the event's own base: a pull request's `HEAD^1`, a queue entry's
> `base_sha`, a push's before-sha. An unresolvable base FAILS, never skips. Check 3 passes a
> signing-file change only as an exact (base blob, new blob) pair listed in the script's
> `APPROVED_CHANGES`, cited to a 40-hex commit holding the new blob. The one entry is
> CeremonyEngine.swift d996a624 → 2e0c7624, held by 924c3c3c (55c113b2's 30 → 90 day line as
> merged with main's 313d8f5a), so the beta → main merge passes.
>
> Deviations:
> - the pull-request base is `HEAD^1`, not the kickoff's `github.base_ref` (exact even after the base
>   moves);
> - the entry cites 924c3c3c, not 55c113b2 (beta-2's blob first exists there);
> - the step's place changed twice: ahead of the harness after splice run 1 skipped it behind the
>   harness, then to the job's last step with `if: ${{ !cancelled() }}` after #775's delta review
>   found that as the first step its failure skipped every later self-test.
>
> Pins proved to discriminate:
> - splice PR #776 run 3 (head 9e08b8ff, run 40958112292, job 123743615936), under the final
>   order:
>   the harness FAILs first and the private-address steps are skipped, but the real-tree step
>   still runs and FAILs check 1 (`Probe.swift`) and check 3 (`RootSigner.swift`, vs HEAD^1
>   288ea4d4);
> - its twin, #775 at 288ea4d4 (run 40958106166, job 123743612170): the harness passes, then the
>   real-tree step prints all six PASS lines vs 3f5b5f53;
> - #776 run 2 (run 40945425022, job 123699567063) proved the same two FAILs under the earlier
>   order, and run 1 (run 40941924214) recorded the skip that moved the step;
> - the harness's check-3 cases P4 and M38–M46 plus an M0 for check 3 (9 targeted cases). Local
>   splices showed M40, M41, M43, M45 and M46 each discriminate, and M42 fails for check 3 alone.
>
> The two-commit procedure for future ruled edits is ruled (rr-t9-23-4); its ruleset alternative is
> owed as t9/24.

*2026-12-22, closed by the operator. The step is still the job's last one on main. `APPROVED_CHANGES` has
more entries now: "the one entry" above is as of 2026-10-30.*
