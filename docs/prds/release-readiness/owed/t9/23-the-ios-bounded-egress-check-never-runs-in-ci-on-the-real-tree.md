# owed/release-readiness/t9/23 — the iOS bounded-egress check never runs in CI on the real tree
> **Status:** Owed
> **Kind:** hardening
> **Owed-because:** cost
> **Filed:** 2026-10-29 — the release-readiness coordinator's slot B15 (`.claude/rr-launch-round-1026.md`), by the operator's ruling of 2026-10-26 (cf-egress-check3-1: the W1–W3 phone builds run the check with an explicit beta-2 base, plus this owed item to run it in CI); written up by the t9/23 builder

## The gap

`ios/tools/assert-bounded-egress.sh` keeps Proxenos Root's one network exception scoped. It has
five checks:

1. one network-speaking file;
2. no App Transport Security exception;
3. the `SIGNING_FILES` byte-unchanged against a base ref;
4. one immutable entitlement origin per ring;
5. product ids pinned per ring.

No CI lane runs it on the real tree. CI's `agent-hooks` job runs only its mutation harness,
`ios/tools/test-assert-bounded-egress.sh`, which exercises checks 4 and 5 on fixture repos. The
script's own HONEST LIMIT paragraph gives the reason: check 3 needs a merge base, and a shallow
checkout has none. `docs/architecture/invariants.md` states the same, "runbook-invoked, not
CI-covered".

So a change to `ios/` that widens the app's egress fails nothing on the pull request: a second
networked file, an ATS exception, a second origin, or an edit to a ceremony/signing file. It is
caught only if the author runs the script by hand and pastes its output into the commit body. The
operator's 2026-10-26 ruling covers the W1–W3 phone builds by hand and owes this CI run.

Checks 1, 2, 4 and 5 need no base at all; only check 3 does.

## Bounds

- It is a tripwire for accidental widening, not a sandbox: the script greps for the shape of an
  honest client, and a deliberate evasion stays the reviewer's job (the script's header).
- Measured 2026-10-29 on macOS:
  - the beta-2 tree (a5501249) passes against `origin/release-readiness/beta-2`;
  - main's tree (2ca3eabd) passes its older four-check copy against `origin/main`;
  - the beta-2 tree against `origin/main` fails check 3 on `CeremonyEngine.swift` alone. That is
    55c113b2 (member-cert validity 30 → 90 days), the enumerated expected FAIL for the beta → main
    merge.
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
- **The beta → main merge's one expected check-3 FAIL** needs an answer before that PR can pass:
  - an allow-list of exact, commit-cited signing-file transitions in the script;
  - an exemption for that one PR;
  - or an operator-applied label.

  The operator rules (rr-t9-23-2).
