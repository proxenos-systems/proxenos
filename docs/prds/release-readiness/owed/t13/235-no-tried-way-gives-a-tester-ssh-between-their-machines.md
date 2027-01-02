# owed/release-readiness/t13/235 — no tried way gives a tester SSH between their machines

> **Status:** Owed
> **Kind:** limitation
> **Owed-because:** second-opinion
> **Blocking:** **Gate BETA, outside distribution** (rr-operator-3892; PRD DIST-20): before the first outside tester,
> the way to an SSH permission is tried once on the test mesh, and the testers' page and the operator runbook describe
> it; or the operator decides that testers start without SSH.
> **Filed:** 2027-01-01 — from the review of PR #1214; number assigned by the orchestrator

## The gap

With the default settings, SSH over the mesh needs a permission that the tester signs on the phone. LLM Root cannot make
it (`owed/release-readiness/t13/232`), so the operator prepares a request file with `mesh-root compose-request`. Nobody
has tried this with a tester's mesh:

- The operator needs the newest member list of the tester, with every machine in it. Of the files that the operator
  gets, the table "What the beta records" in `docs/beta/README.md` names only the first list.
- `docs/beta/operator-runbook.md` has no step for it.

Until then `docs/beta/README.md` says that SSH between machines is not ready for testers.

## Candidate fix

One try on the test mesh, from the phone's list to an `ssh` that works. Then the step in the runbook, the row in the
table with how long the list is kept, and the paragraph for testers.
