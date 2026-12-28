| Id | Date | Decision |
|---|---|---|
| rr-operator-3140 | 2026-12-27 | Operator: one build setting decides whether LLM Root offers the relay subscription, off in the production app and on in the beta app; the words of the page without it are approved. [§](#rr-operator-3140--one-setting-decides-whether-llm-root-offers-the-relay-subscription) |

### rr-operator-3140 — one setting decides whether LLM Root offers the relay subscription

- **Date:** 2026-12-27
- **Decided by:** operator
- **Status:** in force
- **Question:** No released app offers relay access before a sale (rr-operator-3109), but every build of LLM Root shows a purchase page. How is it left out of the production app, and what does the page say then?
- **Decision:** One setting, `RelaySales.offered`: off in the production app, on in the beta app. Off, the app shows no purchase, price or Restore and asks neither the App Store nor the entitlement service. The page stays, shorter, as "Relay options", with the approved words and both policy links. The purchase code stays in the app, unused, and the notes for Apple's review are to say so. Starting a sale changes the setting in a new version. Taking the code out would be a new question.
- **Why:** What was shown: holding the product back at the App Store leaves a page with a red error. Apple wants the privacy policy link inside the app, and this page holds the only one. No version was released on the App Store, so nobody needs Restore there.
- **Supersedes:** none
