# owed/release-readiness/t14/09 — the desktop app must name the way to subscribe again when a sale starts

> **Status:** Owed
> **Kind:** deferred-feature
> **Owed-because:** later-phase
> **Blocking:** Before the first paid release of relay access.
> **Filed:** 2026-12-28 — #1140's review; number assigned by the orchestrator

## The gap

Since t14/06 no text of the desktop app says where to subscribe, because relay access is not on sale. ADR 0028, decision 21 says that the Fleet pane names the way to subscribe again when customers get the offer. No setting switches the words, so without a change the pane would go on telling a refused mesh only to use its own relay or to run LAN-only.

## Candidate fix

The banner in `app/src/lib/relayGate.ts` (`NO_ACCESS_BANNER`) says where to subscribe. The words are the operator's. The test `never tells anybody to subscribe` in `app/tests/relayGate.test.ts` forbids that today, so it changes in the same commit. The desktop release that carries the words comes out when customers get the offer, not before.

**In LLM Root:** starting the sale may be a "significant change" under the age laws that `owed/release-readiness/t13/69` names, and Apple then expects the app to show a notice (`significantAppChangeRequiresAdultNotification`). Counsel says whether it is one (`owed/release-readiness/t13/71`).
