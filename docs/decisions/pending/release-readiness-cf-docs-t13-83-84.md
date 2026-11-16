| Id | Date | Decision |
|---|---|---|
| rr-seat-versions-15 | 2026-11-11 | Operator: the test-mesh seat that stayed unreachable after a hot-installed epoch is filed as one owed item, t13/84, at severity low, blocking nothing; the test-mesh runbook carries a restart precaution until its measurement. [§](#rr-seat-versions-15--a-lapsed-seats-hot-install-is-filed-as-owed-t1384-low) |
| rr-compose-path-1 | 2026-11-11 | Operator: adding a mesh member without its private keys is owed as t13/83; phone-side compose is the next design session after W3, plan first; broader tester onboarding waits on it provisionally; a public-values compose option is built only if the plan's size calls for it. [§](#rr-compose-path-1--phone-side-compose-is-the-path-to-adding-a-member-without-its-keys) |

### rr-seat-versions-15 — a lapsed seat's hot install is filed as owed t13/84, low

- **Date:** 2026-11-11
- **Decided by:** operator (file it, at severity low, blocking nothing); arbiter (the runbook precaution, accepted by the operator the same day)
- **Status:** in force
- **Question:** During the 2026-11-11 seat updates, a test-mesh seat on 0.28.0 that had started after its certificates lapsed (empty membership) took a fresh epoch by hot install and stayed unreachable from both peers until it was restarted onto 0.31.0; a peer on 0.27.2 in the same position reached the third seat. The restart and the version change came together, and the network was not excluded by measurement. Should the finding be filed, and at what weight?
- **Decision:** One owed item, t13/84, at severity low, blocking nothing. It owes one measurement: whether a 0.31.0 seat whose certificates have lapsed recovers by a hot-installed epoch without a restart. The arbiter added: until that measurement, `tools/fleet/test-mesh.md` says to restart proxd after installing an epoch on a seat whose certificates had lapsed.
- **Why:** The operator picked the option the arbiter recommended and gave no reason of their own. The arbiter's reasons: the seat recovered on a restart and the cause is unproven, so the item is low; a seat whose certificates lapse and are then re-minted takes the new snapshot the same way, and whether 0.31.0 recovers without a restart is unmeasured; under enforcement a lapsed seat that stays unreachable is a silent outage, so a cheap restart stands in until the measurement.
- **Supersedes:** none

### rr-compose-path-1 — phone-side compose is the path to adding a member without its keys

- **Date:** 2026-11-11
- **Decided by:** operator
- **Status:** partly superseded by rr-compose-path-2
- **Question:** A mesh that uses a paid relay must list the relay's coordinator as a member of its own snapshot, and the only composer that adds members (`mesh-root compose-request --new`) needs each new member's private keys on the composing machine. An outside tester therefore has no supported way to add the beta relay to their mesh, and adding any running seat copies its keys to the composer. What is the path, and what waits on it?
- **Decision:** Four items. (1) Phone-side compose (add a member by its public identity, the relay's coordinator included; create a first mesh; default grants; iOS first with the Android root app kept in step) is the next design session after W3, plan first. (2) Broader tester onboarding waits on it, provisionally; the operator confirms or relaxes that when the plan returns with a size. (3) The requirement is filed now as owed t13/83, tracked against the beta relays (owed t13/64, DIST-2). (4) A compose option taking public values is built only if the plan's size says onboarding would otherwise wait too long. t13/83 is not a Gate BETA criterion and does not gate W3.
- **Why:** The operator raised phone-side compose themselves as the place where composing should ideally happen, and called adding machines a key tester scenario whose experience has to be right. The arbiter's part: the gate sits on broader tester onboarding, not on Gate BETA or W3, and stays provisional until the plan has a size; an interim desktop option would be built and then retired, so it is built only if the size calls for it; filing the requirement now keeps the dependency visible beside the beta relays.
- **Supersedes:** none
