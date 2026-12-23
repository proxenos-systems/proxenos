# owed/release-readiness/t9/134 — The census self-test reads no section document, so the corpus's section branch has no pin

> **Status:** Owed
> **Kind:** defect
> **Severity:** minor
> **Owed-because:** cost
> **Blocking:** None (operator, 2026-12-22)
> **Filed:** 2026-12-09 — #910's freeze sheet (its splice S13), by the operator's pick (rr-910-s13-1);
> number assigned by the orchestrator

## The gap

The t9/75 census in `tools/evidence/evidence.mjs` reads one document by section: `censusCorpus` adds
the release-readiness README with its `## Close texts` heading (`CENSUS_SECTIONS`), and `census`
reads only that section through `sectionOf`. The census self-test passes it no document with a
section, so neither the section branch nor `sectionOf` has a pin. A splice that drops the README's
Close texts section from the corpus survives: evidence-self-test MET, run
20261209-031740Z-9794-000000 (not cited by #910's batch).

## Bounds

- Tooling only; the census record #910 commits is not re-read here.
- #910's PR description names the missing pin.

## Candidate fix

A census self-test row over a document read by section (a cited name inside the section is counted,
one outside it is not), with a splice that drops the section branch, cited as discriminating.
