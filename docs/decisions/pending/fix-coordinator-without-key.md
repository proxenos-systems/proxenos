| Id | Date | Decision |
|---|---|---|
| rr-operator-coord-keyless-1 | 2026-12-25 | Operator: in an outside tester's mesh, the relay's coordinator is a member with no capability key, from the mesh's first member list on. This replaces the condition that its key is made and destroyed on the tester's own machine. The phone's line for such a member loses its last sentence, and the beta coordinator's public id is printed in the tester notice. [§](#rr-operator-coord-keyless-1--the-relays-coordinator-holds-no-key-in-a-testers-mesh) |

### rr-operator-coord-keyless-1 — the relay's coordinator holds no key in a tester's mesh

- **Date:** 2026-12-25
- **Decided by:** operator
- **Status:** in force
- **Question:** rr-compose-path-3 allows an outside tester's mesh only if its coordinator's capability key is made and destroyed on the tester's own machine. A survey found that the phone, a seat and agora already accept a coordinator with no key. (1) Shall the coordinator hold no capability key at all, from the first member list on, with DIST-14 reworded to say so? (2) Shall the phone's line for a member with no key lose the sentence that it can still connect as a member and use granted access? (3) Shall the beta coordinator's public id be printed in the public tester notice?
- **Decision:** Yes to all three, as shown. The merges, any app build on a device and any other public text come back to the operator.
- **Why:** The reasons shown: a copy of the key that survived could sign requests in the coordinator's name, and none has to be made; the sentence on the phone is no longer true; and with the id in the notice a tester can compare it on the phone before signing.
- **Supersedes:** rr-compose-path-3 (in part: the condition that the coordinator's key is made and destroyed on the tester's own machine; the gate before the first outside tester's mesh stands); rr-keyless-f-3 (in part: the no-key line's last sentence, that such a member can still connect and use its grants); rr-owed-dist-lines-1117-1 (in part: the condition that DIST-14 records); rr-compose-q4-1 (in part: the fallback, a key that is made and then discarded); rr-compose-q8-2 (in part: that the key step is done on the tester's own machine; that no stopgap tool is written stands)
