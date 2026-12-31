# owed/release-readiness/t14 — owed items

> **Phase:** Open

<!-- tracker:index:begin -->

**[01](./01-the-subscription-store-binds-a-renewal-only-while-the-subscription-page-is-open.md)** the subscription store binds a renewal only while the subscription page is open — Owed · hardening · later-phase.

**[02](./02-the-phones-request-building-steps-do-not-use-the-approval-screens-icons.md)** The phone's request-building steps do not use the approval screen's icons — Fixed · deferred-feature · later-phase. Fixed: 9d0732655 (2026-12-28) — shipped ios/ProxenosRoot/ProxenosRoot/ApprovalGlyph.swift::renew; deviation Renew is one button and not a screen of steps, so it shows one icon, and a later request-building screen brings its own check; pin ios/ProxenosRoot/ProxenosRootTests/RenewalTests.swift::theButtonSaysWhatItSignsWithTheListsIcon; run 20261228-191851Z-30306-000000 MET 0/1; applies when LLM Root offers to prepare a renewal

**[03](./03-the-approval-screens-source-check-does-not-see-a-navigation-links-or-a-screen-titles-literal.md)** The approval screen's source check does not see a navigation link's or a screen title's literal — Owed · hardening · cost.

**[04](./04-the-free-period-lines-storekit-half-has-no-test.md)** the free-period line's StoreKit half has no test — Owed · limitation · later-phase.

<!-- owed/release-readiness/t14/05: unfiled -->

**[06](./06-the-released-apps-offer-relay-access-that-is-not-on-sale.md)** the released apps offer relay access that is not on sale — Fixed · deferred-feature · later-phase. Fixed: 01b966dd7ef1235fe80a05b72d40ac0304ca92f3 (2026-12-27) — shipped app/src/lib/relayGate.ts::NO_ACCESS_BANNER; deviation the desktop app has no setting, because its new words are true with and without a sale, and that the pane shows exactly these words was read and looked at in pictures but has no test; pin app/tests/relayGate.test.ts::never tells anybody to subscribe; run 20261228-074812Z-61080-000000 MET 1/2; applies when always for the desktop app, and in the production build for LLM Root

**[07](./07-the-fleet-pane-reads-subscribed-for-every-kind-of-relay-access.md)** the Fleet pane reads "subscribed" for every kind of relay access — Owed · defect · low · later-phase.

**[08](./08-apples-privacy-file-declares-data-that-the-production-app-does-not-collect.md)** The privacy answer for the production app in App Store Connect is still to be published — Owed · limitation · later-phase.

**[09](./09-the-desktop-app-must-name-the-way-to-subscribe-again-when-a-sale-starts.md)** the desktop app must name the way to subscribe again when a sale starts — Owed · deferred-feature · later-phase.

**[10](./10-tester-builds-of-llm-root-still-sign-a-request-file-that-adds-a-machine-or-changes-a-machine-s-keys.md)** Tester builds of LLM Root still sign a request file that adds a machine or changes a machine's keys — Fixed · deferred-feature · later-phase. Fixed: 1c41ca172 (2026-12-30) — shipped ios/ProxenosRoot/ProxenosRoot/ContentView.swift::openFromFile; deviation the refusal follows the relay that a build offers and has no switch of its own, and a phone whose member list is missing or damaged still takes an all-new request from a file; pin ios/ProxenosRoot/ProxenosRootTests/NewMachineTests.swift::onlyABuildThatCanAddTheRelayRefuses; run 20261230-201420Z-72608-000000 MET 0/1; applies when the build can add the relay, today LLM Root Beta alone

**[11](./11-llm-root-cuts-labels-outside-the-review-at-the-large-text-sizes.md)** LLM Root cuts labels outside the review at the large text sizes — Owed · defect · low · later-phase.

<!-- owed/release-readiness/t14/12: unfiled -->

<!-- owed/release-readiness/t14/13: unfiled -->

<!-- owed/release-readiness/t14/14: unfiled -->

<!-- owed/release-readiness/t14/15: unfiled -->

<!-- owed/release-readiness/t14/16: unfiled -->

<!-- owed/release-readiness/t14/17: unfiled -->

<!-- owed/release-readiness/t14/18: unfiled -->

<!-- owed/release-readiness/t14/19: unfiled -->

<!-- owed/release-readiness/t14/20: unfiled -->

<!-- owed/release-readiness/t14/21: unfiled -->

<!-- owed/release-readiness/t14/22: unfiled -->

<!-- owed/release-readiness/t14/23: unfiled -->

<!-- owed/release-readiness/t14/24: unfiled -->

<!-- owed/release-readiness/t14/25: unfiled -->

<!-- owed/release-readiness/t14/26: unfiled -->

<!-- owed/release-readiness/t14/27: unfiled -->

<!-- owed/release-readiness/t14/28: unfiled -->

<!-- owed/release-readiness/t14/29: unfiled -->

<!-- owed/release-readiness/t14/30: unfiled -->

<!-- tracker:index:end -->
