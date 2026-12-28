| Id | Date | Decision |
|---|---|---|
| rr-operator-3148 | 2026-12-27 | Operator: the desktop app tells a mesh that a Proxenos relay refuses that it has no access, and nothing of a subscription; when customers get the offer, the Fleet pane says again where to subscribe. [§](#rr-operator-3148--the-desktop-app-speaks-of-access-not-of-a-subscription) |

### rr-operator-3148 — the desktop app speaks of access, not of a subscription

- **Date:** 2026-12-27
- **Decided by:** operator
- **Status:** in force
- **Question:** No released app tells anybody to subscribe before customers get the offer (ADR 0028, decision 21), but the desktop app's Fleet pane sends a refused mesh to a subscription in LLM Root. What does it say?
- **Decision:** The approved words: the mesh has no access to these relays; use your own relay or run LAN-only; the label "no access" and its hover text. No setting. Decision 21 gains one sentence, that the pane says again where to subscribe once customers get the offer, and `invariants.md` names the banner on missing access.
- **Why:** What was shown: the new words are true with and without a sale, and one desktop app serves testers and customers, so a build setting could not tell them apart. The label "subscribed" stays as it is.
- **Supersedes:** none
