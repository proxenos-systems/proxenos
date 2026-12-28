# owed/release-readiness/t14/06 — the released apps offer relay access that is not on sale

> **Status:** Fixed
> **Kind:** deferred-feature
> **Owed-because:** later-phase
> **Blocking:** **Gate RELEASE**, before the first public release, unless that release brings customers the offer or they already have it.
> **Filed:** 2026-12-27 — #1129's review; number assigned by the clerk
> **Fixed:** 01b966dd7ef1235fe80a05b72d40ac0304ca92f3 (2026-12-27) — shipped app/src/lib/relayGate.ts::NO_ACCESS_BANNER; deviation the desktop app has no setting, because its new words are true with and without a sale, and that the pane shows exactly these words was read and looked at in pictures but has no test; pin app/tests/relayGate.test.ts::never tells anybody to subscribe; run 20261228-074812Z-61080-000000 MET 1/2; applies when always for the desktop app, and in the production build for LLM Root

## The gap

When a relay refused a mesh, the desktop app's Fleet pane said "Proxenos relays serve subscribed meshes. Subscribe on your phone in LLM Root", and labelled the relay "not subscribed". LLM Root showed a purchase page in every build. Relay access is not on sale, so both offered something that nobody can buy.

## Candidate fix

Built, in two halves:

- **LLM Root** (#1138): `RelaySales.offered` is off in the production build. The page is then "Relay options", with no price, purchase or request to the App Store, and `RelaySalesTests` pins it. The beta app keeps its page: the sandbox rehearsal and testers' Restore need it.
- **The desktop app**: the banner says that the relays refused the mesh, and what works without them. The label reads "no access". A mesh that has a subscription row keeps working. The cited run brings the old label back, and the test fails. Run 20261228-074813Z-61495-000000 does the same for the old banner.

When customers get the offer, the Fleet pane says again where to subscribe (ADR 0028, decision 21; `owed/release-readiness/t14/09`). What the App Store review notes say until then is in the T12 section of the release-readiness README.
