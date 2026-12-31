| Id | Date | Decision |
|---|---|---|
| rr-operator-3691 | 2026-12-31 | Operator: ADR 0028's door amendment, rule 3, and the t9/99 row of the security posture say that a seat refuses a removed device once it holds the newer list, no longer that every seat does. [§](#rr-operator-3691--which-seats-refuse-a-removed-device) |
| rr-operator-3685 | 2026-12-31 | Operator: the threat model's point on the relay says that no warning comes, no longer that nothing tells you, and that Fleet can show whether the relay has the new list. [§](#rr-operator-3685--what-the-threat-model-says-about-the-relay) |
| rr-operator-3647 | 2026-12-30 | Operator: the status field `has_installed_list` is approved as a permanent name (tag 4 of `MeshCoordinatorConnProto`), with its sentence in the invariants, the changed row of the security posture, and two sentences of the guide that are more exact than the ones approved before. [§](#rr-operator-3647--the-status-field-that-says-whether-the-relay-has-the-list) |
| rr-operator-3639 | 2026-12-30 | Operator: the relay's lag after a removal is accepted for the public store release too, with the limit stated to users in the guide and a line in the desktop app that shows whether the relay has the new member list. The removal from the phone alone is wanted before that release and does not block it. [§](#rr-operator-3639--the-relays-lag-is-accepted-for-the-public-store-release) |
| rr-operator-3638 | 2026-12-30 | Operator: the relay's lag after a removal is accepted for testers. The whole removal on the phone becomes a follow-up item of its own that blocks nothing, with a plan first. [§](#rr-operator-3638--the-relays-lag-is-accepted-for-testers) |

### rr-operator-3691 — which seats refuse a removed device

- **Date:** 2026-12-31
- **Decided by:** operator
- **Status:** in force
- **Question:** ADR 0028's door amendment, rule 3, and the t9/99 row of the security posture say that seats refuse a removed device throughout. May both say instead that a seat that holds the newer member list refuses it?
- **Decision:** Yes, both texts as shown. The product does not change.
- **Why:** The operator gave no reason. Shown with the question: a machine that does not have the newer list yet still lets the device in until the list reaches it, and the row of future/0058 already says it that way.
- **Supersedes:** rr-door-relay-lag-1 (in part: the words "seats refuse it throughout" in rule 3)

### rr-operator-3685 — what the threat model says about the relay

- **Date:** 2026-12-31
- **Decided by:** operator
- **Status:** in force
- **Question:** The threat model says that a relay can let a removed machine back in, "and nothing tells you". With the new line in Fleet that is no longer true. May it say instead that no warning comes, and that on a machine with the new list Fleet can show whether the relay has the list too?
- **Decision:** Yes, the text as shown.
- **Why:** The operator gave no reason. Shown with the question: there is still no warning, so somebody has to look; and a relay that was entered with a key shows no line, hence "can show".
- **Supersedes:** rr-operator-threat-model-1 (in part: the words "and nothing tells you" in the point on the relay)

### rr-operator-3647 — the status field that says whether the relay has the list

- **Date:** 2026-12-30
- **Decided by:** operator
- **Status:** in force
- **Question:** Are the field name `has_installed_list`, the new sentence in the invariants, the changed row of the security posture and two new sentences of the guide approved as they stand?
- **Decision:** Yes, all four. The two sentences also go into the release text. The guide now says which machine ends the removed machine's access after the relay restarts, and that Fleet speaks of the list on the machine where it is open.
- **Why:** The operator gave no reason. Shown with the question: the two old sentences of the guide were not exact. The line has two limits: a relay that was entered in the member list with a key shows none, and for up to 5 seconds it can say "not yet" although the relay is ahead.
- **Supersedes:** rr-operator-3639 (in part: the two sentences of the guide)

### rr-operator-3639 — the relay's lag is accepted for the public store release

- **Date:** 2026-12-30
- **Decided by:** operator
- **Status:** partly superseded by rr-operator-3647
- **Question:** After a machine is removed, a relay can go on admitting it until a machine with the new member list gives the relay that list. Is that accepted for the public store release too, with sentences in the user guide that say so and a line in the desktop app that shows whether the relay has the new list?
- **Decision:** Yes. Owed t9/99 blocks the public store release no longer. The sentences for the guide and the release text, and the app's line, were approved as shown. The removal from the phone alone should come before that release if it can, and does not block it. The name of the new status field was not part of this decision.
- **Why:** The operator gave no reason. The question itself was one line. Shown shortly before it, with the question on testers: the machines that have the new list refuse the removed one; a machine that has it and is connected to the relay passes it on, probably within seconds, which was not measured; until then the removed machine can use the relay, for about 90 days after its last signing at the longest.
- **Supersedes:** rr-door-relay-lag-1 (in part: that owed t9/99 blocks the public store release)

### rr-operator-3638 — the relay's lag is accepted for testers

- **Date:** 2026-12-30
- **Decided by:** operator
- **Status:** in force
- **Question:** Is the relay's lag after a removal accepted for testers, or does the phone deliver the new member list to the relay first?
- **Decision:** It is accepted for testers. The whole removal on the phone, with the request made there and the list delivered from there, becomes an owed item of its own that blocks nothing. A plan comes before any code. This decision changes neither the phone app's egress rule nor ADR 0028.
- **Why:** The operator gave no reason. Shown with the question: a delivery by the phone needs a change of its egress rule, a way in at the relay, which takes a list only from a member of the mesh, and a security review.
- **Supersedes:** rr-door-relay-lag-1 (in part: that the phone's delivery is due by the public store release)
