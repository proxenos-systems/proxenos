# owed/release-readiness/t14/10 — Tester builds of LLM Root still sign a request file that adds a machine or changes a machine's keys

> **Status:** Owed
> **Kind:** deferred-feature
> **Owed-because:** later-phase
> **Blocking:** Pending: the build in which the phone can add a relay does not go out without it (rr-operator-3354)
> **Filed:** 2026-12-28 — the review of PR #1165; number assigned by the orchestrator

## The gap

Tester builds of LLM Root were to refuse, from the first version, a request file that adds a machine or changes a
machine's keys (rr-join-importer-1): with a file, nothing asks the person to compare eight words with the new machine.
"Add a machine" on the phone will ask for them once it has its screens. Until then a file is the only way to add a
machine, and after that a first mesh on a relay still needs one, because the phone cannot add a relay yet. So tester
builds take such a file today, as every build does. The refusal starts in the build in which the phone can add a relay
(rr-operator-3354). It waits for that relay add, slice A of phone-side compose (B3 in
`docs/prds/phone-ux/composer-and-review-plan.md`).

## Bounds

- The review shows an added machine and a changed key before the signing, wherever the request came from.
- Tester builds go on taking a file that renews, changes relays or carries a grant set. Development builds keep the
  whole importer.

## Candidate fix

The refusal, its two approved sentences and its changelog line come with the relay add, or stay switched off until
then, with a test for each kind of build.
