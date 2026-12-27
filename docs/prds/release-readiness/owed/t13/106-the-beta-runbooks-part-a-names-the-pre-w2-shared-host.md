# owed/release-readiness/t13/106 — The beta runbook's Part A, A10 included, still names the pre-W2 shared host

> **Status:** Fixed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** cost
> **Blocking:** fixed before step A10 runs at the beta's end (the operator's pick of 2026-11-27).
> **Filed:** 2026-11-27 — docs-lane-j, from the fixer pass of its local review round; number assigned by the orchestrator
> **Fixed:** aa3a773573c9212ff769e9d89930323d66dc4fe7 (2026-12-26) — shipped docs/beta/operator-runbook.md::proxenos-entitlement-beta-1; deviation the steps that guarded production on a shared host are taken out, and A10 stops the host's web proxy; pin none a runbook text, which no test can pin; run none; applies when always

## The gap

W2 built the beta ring on its own hosts (`docs/beta/operator-runbook.md`, "As run in W2: two
dedicated US hosts"), and Part A's commands still name the shared entitlement host that was planned
before W2: 28 command lines of Part A, 7 of them in A10, the decommission step.

Run as written, A10 acts on the production host and leaves the beta host's database, key and logs in
place, against the tester notice's promise that the database is destroyed within 30 days of the
beta's end (`docs/beta/README.md`). For Part A, the "As run in W2" note is what says to run the
commands on `proxenos-entitlement-beta-1`.

**Update, 2026-12-22: A2 is done, the rest of Part A is not.** A2's three commands that reach a host
now name `<beta entitlement host>`, and the "As run in W2" note says so. The other 26 command lines of
Part A still name the shared host, 7 of them in A10.

*2026-12-26: done. Every login of Part A names `<beta entitlement host>`, and no line of the runbook
has the production host's placeholder any more (searched at the closing commit). The smaller lines
below are corrected too.*

## Smaller stale lines

- `docs/prds/release-readiness/README.md`: the Defaults bullet "The beta ring's hosts" (a second
  compose project on the existing entitlement host; its as-built sentence says otherwise) and the
  custody table's row "Beta issuer key" ("while co-hosted") read as co-hosted.
- `docs/beta/operator-runbook.md`: the opening's "Nothing here has been run yet."
- `docs/beta/operator-runbook.md`: Part B's "The operator rules before W2."

## Candidate fix

Put the `<beta entitlement host>` placeholder, which B4 and Part D use, in Part A's commands, and
correct the lines above. No command was rewritten when this was filed.
