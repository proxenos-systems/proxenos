# owed/release-readiness/t14/10 — Tester builds of LLM Root still sign a request file that adds a machine or changes a machine's keys

> **Status:** Fixed
> **Kind:** deferred-feature
> **Owed-because:** later-phase
> **Blocking:** Pending: the build in which the phone can add a relay does not go out without it (rr-operator-3354)
> **Filed:** 2026-12-28 — the review of PR #1165; number assigned by the orchestrator
> **Fixed:** 1c41ca172 (2026-12-30) — shipped ios/ProxenosRoot/ProxenosRoot/ContentView.swift::openFromFile; deviation the refusal follows the relay that a build offers and has no switch of its own, and a phone whose member list is missing or damaged still takes an all-new request from a file; pin ios/ProxenosRoot/ProxenosRootTests/NewMachineTests.swift::onlyABuildThatCanAddTheRelayRefuses; run 20261230-201420Z-72608-000000 MET 0/1; applies when the build can add the relay, today LLM Root Beta alone

## The gap

Tester builds of LLM Root were to refuse, from the first version, a request file that adds a machine or changes a
machine's keys (rr-join-importer-1): with a file, nothing asks the person to compare eight words with the new machine.
"Add a machine" on the phone asks for them. A first mesh on a relay still needs a file, because the phone cannot add
a relay yet. So tester builds take such a file today, as every build does. The refusal starts in the build in which the
phone can add a relay (rr-operator-3354). It waits for that relay add, slice A of phone-side compose (B3 in
`docs/prds/phone-ux/composer-and-review-plan.md`).

## Bounds

- The review shows an added machine and a changed key before the signing, wherever the request came from.
- Tester builds go on taking a file that renews, changes relays or carries a grant set. Development builds keep the
  whole importer.

## Candidate fix

The refusal and its two approved sentences are built and switched off: `RequestFileRule` in
`ios/ProxenosRoot/ProxenosRoot/NewMachine.swift`, with tests for both positions of the switch. With the relay add:

- The switch goes on in tester builds only, with a test for each kind of build and the changelog line.
- Before that, the rule tells a phone without a member list from one whose list can't be read. Today it lets every
  request through in both cases.
- The join text names the relay's coordinator, so that `proxd join` can write the machine's settings.

*2026-12-30: fixed as the close line says. Two things stay open:*

- On a phone that has lost its member list, a file can still bring keys that nobody has compared. The review shows
  them before the signing.
- The production app offers no relay, so it still takes such a file. The refusal starts there with production's
  relay, and the operator decides on that build then.
