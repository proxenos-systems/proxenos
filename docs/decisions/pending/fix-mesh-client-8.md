| Id | Date | Decision |
|---|---|---|
| rr-operator-sandbox-bound-3 | 2026-12-24 | Spent. Operator: the rule on one sandbox's inference channel gets three more sentences: what is free goes to whoever fits, bodies without a declared length can block each other, and a refused request has no `route.decided` row; and its list of tests one more name. The limits do not change. |
| rr-operator-sandbox-bound-2 | 2026-12-24 | Spent. Operator: in the rule on one sandbox's inference channel, the clause on when a request's place goes back is made exact, and the list of tests gets one more name. The limits do not change. |
| rr-operator-mesh-target-bound-5 | 2026-12-24 | Spent. Operator: the entry of IPC tag 102 in the invariants gets one more sentence, on when the ssh dial door resets the mesh stream instead of ending it. |
| rr-operator-sandbox-bound-1 | 2026-12-24 | Operator: one sandbox's inference channel holds at most 256 open requests, 256 MiB of request bodies and 288 connections; a request over a limit waits 30 s and gets a 429, and a connection that sends no request for 120 s is closed. [§](#rr-operator-sandbox-bound-1--limits-on-one-sandboxs-inference-channel) |

### rr-operator-sandbox-bound-1 — limits on one sandbox's inference channel

- **Date:** 2026-12-24
- **Decided by:** operator
- **Status:** in force
- **Question:** May one sandbox's inference channel have limits: 256 open requests, 256 MiB of request bodies together and 288 connections, with a wait of 30 s and then a 429, and HTTP/1 only? May proxd close a connection that sends no request for 120 s? And may the invariants, CLAUDE.md and the changelog say so, each as shown?
- **Decision:** Yes to the limits, to the 120 s and to the three texts, as shown.
- **Why:** The operator gave no reason. What was shown: without the 120 s, 288 silent connections would shut a sandbox out of its own inference for good, and common clients close an idle connection themselves after 90 s or less. Large requests that wait for a slow model count for all that time: of 5 MB requests about 50 fit at once. A request to a model that never answers keeps its place until the program in the sandbox gives up; 256 of them stop that sandbox's inference, and no other's. Told to the operator after the decision: four requests with the largest bodies are enough to stop its other requests that have one. An answer that is not streamed is held whole, up to 64 MiB, and is not counted. There is no limit for all sandboxes together, and none on the host listener.
- **Supersedes:** none
