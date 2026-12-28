# owed/release-readiness/t14/06 — the released apps offer relay access that is not on sale

> **Status:** Owed
> **Kind:** deferred-feature
> **Owed-because:** later-phase
> **Blocking:** **Gate RELEASE**, before the first public release, unless that release brings customers the offer or they already have it.
> **Filed:** 2026-12-27 — #1129's review; number assigned by the clerk

## The gap

The desktop app's Fleet pane tells a mesh whose relay access is refused "Proxenos relays serve subscribed meshes. Subscribe on your phone in LLM Root", and labels it "not subscribed". LLM Root offers no subscription in a build without a sale, so the sentence points to a page that is not there.

The phone's half is done: `RelaySales.offered` is off in the production build. The page is then "Relay options", with no price, purchase or request to the App Store, and `RelaySalesTests` pins it.

## Candidate fix

A desktop release without a sale shows neither, and a test pins it. A mesh that already has a subscription row keeps working. The beta app keeps its page: the sandbox rehearsal and testers' Restore need it.

The review notes of a version without a sale say that the purchase code is in the app, unused, and that the product is not part of the submission.
