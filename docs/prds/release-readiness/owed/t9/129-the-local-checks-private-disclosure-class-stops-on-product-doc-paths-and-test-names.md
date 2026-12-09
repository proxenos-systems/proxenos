# owed/release-readiness/t9/129 — The local checks' private disclosure class stops on product doc paths and test names

> **Status:** Owed
> **Kind:** limitation
> **Owed-because:** cost
> **Blocking:** No: contributor-local tooling, not shipped in the product; a stop it raises is waived by a
> ruling, never silently passed.
> **Filed:** 2026-12-08 — the t9/75 census record's staged checks; number assigned by the orchestrator

## The gap

The contributor-local staged checks run one private disclosure class whose every match is a flat stop
(a never-ruled class). Its pattern also matches words that are product names in this repository, so it
stops on tracked doc paths and test names that disclose nothing. On the t9/75 census record at
3ee931d6092be07a671947201777ae47d85cfddb it raised 66 stops, all of them doc paths, backticked names and
test names copied from text already tracked there. The local checks also do not read
`docs/decisions/answered/`, so a ruling's waiver of such a stop cannot turn the row to PASS.

## Candidate fix

- Narrow the class so a product name in a tracked doc path or test name does not match, with a row per
  shape (the census record's lines as fixtures).
- Or let the local checks read `docs/decisions/answered/` as `scripts/checks.sh` does.
- Their trial clone checks out the head detached, so the commit-msg hook it runs there finds no branch and reads
  no answered file (`scripts/checks.py` names it from the branch): pass the branch into the trial, or check out a
  branch of the same name, so a waiver the branch carries is read there too.
