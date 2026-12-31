| Id | Date | Decision |
|---|---|---|
| rr-operator-3140 | 2026-12-27 | Operator: one build setting decides whether LLM Root offers the relay subscription, off in the production app and on in the beta app; the words of the page without it are approved. [§](#rr-operator-3140--one-setting-decides-whether-llm-root-offers-the-relay-subscription) |
| rr-operator-3156 | 2026-12-27 | Operator: `invariants.md` names the phone app's relay page without a sale; a sentence, not a test, covers the beta value of the setting; Apple's privacy file stays as it is until the first App Store submission. [§](#rr-operator-3156--three-points-from-the-review-of-the-relay-page) |

### rr-operator-3140 — one setting decides whether LLM Root offers the relay subscription

- **Date:** 2026-12-27
- **Decided by:** operator
- **Status:** in force
- **Question:** No released app offers relay access before a sale (rr-operator-3109), but every build of LLM Root shows a purchase page. How is it left out of the production app, and what does the page say then?
- **Decision:** One setting, `RelaySales.offered`: off in the production app, on in the beta app. Off, the app shows no purchase, price or Restore and asks neither the App Store nor the entitlement service. The page stays, shorter, as "Relay options", with the approved words and both policy links. The purchase code stays in the app, unused, and the notes for Apple's review are to say so. Starting a sale changes the setting in a new version. Taking the code out would be a new question.
- **Why:** What was shown: holding the product back at the App Store leaves a page with a red error. Apple wants the privacy policy link inside the app, and this page holds the only one. No version was released on the App Store, so nobody needs Restore there.
- **Supersedes:** none

### rr-operator-3156 — three points from the review of the relay page

- **Date:** 2026-12-27
- **Decided by:** operator
- **Status:** partly superseded by rr-operator-3629; rr-operator-3665
- **Question:** The review of #1138 found that the egress rule speaks only of a purchase screen, that no test sees whether the beta app still offers the subscription, and that Apple's privacy file declares data which the production app does not collect without a sale. What changes?
- **Decision:** The egress bullet names the page without a sale and the second reason for its privacy link, App Review 5.1.1(i). A sentence beside the setting says that no test sees the beta value. The privacy file stays; an owed item settles it together with the answers in App Store Connect before the first submission.
- **Why:** What was shown: somebody could take the links off the short page, which holds the app's only privacy link. Testers would see a missing purchase page at once. The beta app shares the privacy file and does collect the data; Apple's pages do not say whether declaring too much does harm.
- **Supersedes:** none
