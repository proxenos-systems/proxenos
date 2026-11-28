# owed/release-readiness/t13/106 — The beta runbook's Part A, A10 included, still names the pre-W2 shared host

> **Status:** Owed
> **Kind:** defect
> **Severity:** medium
> **Owed-because:** cost
> **Blocking:** fixed before step A10 runs at the beta's end (the operator's pick of 2026-11-27).
> **Filed:** 2026-11-27 — docs-lane-j, from the fixer pass of its local review round; number assigned by the orchestrator

*Severity medium is the filer's proposal; the severity is the operator's call, pending.*

## The gap

W2 built the beta ring on its own hosts (`docs/beta/operator-runbook.md`, "As run in W2: two
dedicated US hosts"), and Part A's commands still name the shared entitlement host that was planned
before W2: 28 command lines of Part A, 7 of them in A10, the decommission step.

Run as written, A10 acts on the production host and leaves the beta host's database, key and logs in
place, against the tester notice's promise that the database is destroyed within 30 days of the
beta's end (`docs/beta/README.md`). For Part A, the "As run in W2" note is what says to run the
commands on `proxenos-entitlement-beta-1`.

## Smaller stale lines

- `docs/prds/release-readiness/README.md:385-386` (the Defaults bullet on the beta ring's hosts: a
  second compose project on the existing entitlement host; its as-built sentence says otherwise) and
  `:489` (the custody table's "while co-hosted") read as co-hosted.
- `docs/beta/operator-runbook.md:5`: "Nothing here has been run yet."
- `docs/beta/operator-runbook.md:338`: Part B's "The operator rules before W2."

## Candidate fix

Put the `<beta entitlement host>` placeholder, which B4 and Part D use, in Part A's commands, and
correct the lines above. No command was rewritten when this was filed.
