| Id | Date | Decision |
|---|---|---|
| rr-operator-3148 | 2026-12-27 | Operator: the desktop app tells a mesh that a Proxenos relay refuses that it has no access, and nothing of a subscription; when customers get the offer, the Fleet pane says again where to subscribe. [§](#rr-operator-3148--the-desktop-app-speaks-of-access-not-of-a-subscription) |
| rr-operator-3190 | 2026-12-27 | Operator: the Fleet pane's banner says "these relays", without "Proxenos", because it can name a relay of somebody else. [§](#rr-operator-3190--the-banner-does-not-say-whose-relays-they-are) |
| rr-operator-3202 | 2026-12-27 | Operator: the Fleet pane's banner and the label's hover text say that the relays refused the mesh, not that it has no access, because a mesh with access is refused too while it holds no valid voucher. [§](#rr-operator-3202--the-banner-says-that-the-relays-refused-the-mesh) |
| rr-operator-3203 | 2026-12-27 | Spent. Operator: approved two dated notes in the byzantion phase 10 plan, at contract resolution 3 and at the close of 10.5a, on the banner's new words. |

### rr-operator-3148 — the desktop app speaks of access, not of a subscription

- **Date:** 2026-12-27
- **Decided by:** operator
- **Status:** partly superseded by rr-operator-3190; rr-operator-3202
- **Question:** No released app tells anybody to subscribe before customers get the offer (ADR 0028, decision 21), but the desktop app's Fleet pane sends a refused mesh to a subscription in LLM Root. What does it say?
- **Decision:** The approved words: the mesh has no access to these relays; use your own relay or run LAN-only; the label "no access" and its hover text. No setting. Decision 21 gains one sentence, that the pane says again where to subscribe once customers get the offer, and `invariants.md` names the banner on missing access.
- **Why:** What was shown: the new words are true with and without a sale, and one desktop app serves testers and customers, so a build setting could not tell them apart. The label "subscribed" stays as it is.
- **Supersedes:** none

### rr-operator-3190 — the banner does not say whose relays they are

- **Date:** 2026-12-27
- **Decided by:** operator
- **Status:** partly superseded by rr-operator-3202
- **Question:** The approved banner (rr-operator-3148) began "This mesh has no access to these Proxenos relays." It shows for every relay that refuses with `entitlement:`, so it can list somebody's own relay as a Proxenos relay. Does the word stay?
- **Decision:** It goes: "This mesh has no access to these relays." The rest of the banner stays as approved.
- **Why:** What was shown: without the word the sentence is true for every relay in the list. A banner for Proxenos relays only would be new behaviour.
- **Supersedes:** rr-operator-3148 (in part: the word "Proxenos" in the banner's first sentence)

### rr-operator-3202 — the banner says that the relays refused the mesh

- **Date:** 2026-12-27
- **Decided by:** operator
- **Status:** in force
- **Question:** #1140's review found that the banner "This mesh has no access to these relays." also shows to a mesh that has access, while its machine holds no valid voucher: none yet, or an expired one. Do the words stay?
- **Decision:** They change. Banner: "These relays refused this mesh." Hover text of the label: "This relay refused this mesh." The label "no access" and the rest of the banner stay.
- **Why:** What was shown: the new words are true in every case, but tell a person less. Keeping the old words, and leaving the finer case to t14/07, was the other way.
- **Supersedes:** rr-operator-3148 (in part: the banner's first sentence and the hover text); rr-operator-3190 (in part: the rest of that sentence; "these relays" stays)
