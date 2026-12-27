| Id | Date | Decision |
|---|---|---|
| rr-operator-mesh-inference-1 | 2026-12-25 | Operator: one member's inference requests have limits at the serving seat, in time, in size and in number; an answer ends when its requester takes nothing more of it for 60 s; and the binding texts say so in the words shown. [§](#rr-operator-mesh-inference-1--limits-on-one-members-inference-requests) |

### rr-operator-mesh-inference-1 — limits on one member's inference requests

- **Date:** 2026-12-25
- **Decided by:** operator
- **Status:** in force
- **Question:** May the invariants, the mesh rules file and the phase 7 plan say, each as shown, that one member has at most 256 connections that are served and 256 MiB of request bodies at a serving seat; that a request's header has 30 s and 256 KiB, each frame of its body 60 s and 1 MiB plus 1 KiB, and a response frame at most 2 MiB; that what is left of a refused request's body is read within two limits; and that a request refused before routing has no `route.decided` row? And, as a choice of its own: may an answer end when its requester does not take the next part of it within 60 s?
- **Decision:** Both approved: the texts in the words shown, and the 60 s with its code and its sentence.
- **Why:** The texts follow the code. Without the 60 s, a requester that stays connected but stops reading holds its place in the backend's budget, which all members share. The price was named: who pauses for more than a minute in the middle of a long answer gets it cut off, and sees that. The sheet also said that three bodies at the cap of 64 MiB fit at once, not four.
- **Supersedes:** none
