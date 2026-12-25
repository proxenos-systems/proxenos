| Id | Date | Decision |
|---|---|---|
| rr-operator-mesh-target-bound-4 | 2026-12-24 | Spent. Operator: the list of tests under the rule on streams that are cut gets three more names, and owed t13/14 a dated note on the `closed` frame that a client which does not read may miss. The rule itself does not change. |
| rr-operator-mesh-target-bound-3 | 2026-12-24 | Operator: after an ordinary end of an `ssh` the target's `sshd` has 5 s to read the last bytes; five texts say so, name when a client that does not read gets no last frame, and correct two old notes. [§](#rr-operator-mesh-target-bound-3--five-seconds-for-the-last-bytes) |
| rr-operator-mesh-target-bound-2 | 2026-12-24 | Operator: two sentences of the passage on sandbox streams change: a target lets go of a stream whose dialer is gone, and how long a seat that does not answer holds a slot. [§](#rr-operator-mesh-target-bound-2--two-sentences-on-streams-that-are-cut-and-seats-that-do-not-answer) |
| rr-operator-mesh-target-bound-1 | 2026-12-24 | Operator: all sandboxes of a seat together hold at most 16 SSH streams to one target seat, refused with the permanent reason `mesh_target_stream_limit`; eight texts say so. [§](#rr-operator-mesh-target-bound-1--sixteen-sandbox-streams-to-one-target) |
| rr-operator-mesh-unread-1 | 2026-12-24 | Operator: five texts on the limits of a mesh connection: a paragraph in the invariants, the tests that pin it, its line in the mesh rules, what six sandboxes that do not read can hold up, and the 4 KiB of an ssh open frame. [§](#rr-operator-mesh-unread-1--the-limits-of-a-mesh-connection-in-the-normative-texts) |

### rr-operator-mesh-target-bound-3 — five seconds for the last bytes

- **Date:** 2026-12-24
- **Decided by:** operator
- **Status:** in force
- **Question:** When the `ssh` on this machine is gone, may the target give its `sshd` 5 s more to read what had been sent, and then drop the rest? And may five texts change, each as shown: that sentence in the invariants with the two tests that pin it, a sentence each on the terminal and on the ssh dial for a client that does not read and so gets no last frame, the same in the comment of `proto/ipc.proto`, and dated notes at two places of the gortyn/phase-5 record?
- **Decision:** Yes to the 5 s and to the five texts, as shown.
- **Why:** The operator gave no reason. What was shown: an ordinary session loses nothing; an upload that is killed can lose what a slow target has not read after 5 s, where `main` has no limit; and without a limit 24 programs that never read can stop all SSH between two machines.
- **Supersedes:** none; it adds to rr-operator-mesh-target-bound-2.

### rr-operator-mesh-target-bound-2 — two sentences on streams that are cut and seats that do not answer

- **Date:** 2026-12-24
- **Decided by:** operator
- **Status:** in force
- **Question:** The reset of a sandbox's stream did nothing once the sandbox had ended its own side of the connection: the place was free again, and the unread data stayed at the target. The PR fixes that at the target. May the invariants say so, and may the sentence on a dead seat name the two real times, about 40 s and usually about 100 s, instead of about 60 s, both as shown?
- **Decision:** Yes, both exactly as shown.
- **Why:** The operator gave no reason. What was shown: the PR brought the fault in, and `main` does not have it; a target with an older build keeps the gap until it is updated; and the fix has a cost, because a target now drops what it had not read when the host's own `ssh` dies in the middle of an upload.
- **Supersedes:** rr-operator-mesh-target-bound-1 (in part: the sentences on the reset and on a dead seat)

### rr-operator-mesh-target-bound-1 — sixteen sandbox streams to one target

- **Date:** 2026-12-24
- **Decided by:** operator
- **Status:** partly superseded by rr-operator-mesh-target-bound-2
- **Question:** With the limits of rr-operator-mesh-unread-1, 24 full SSH streams that nobody reads stop all other SSH from a seat to the same target, a new `ssh` included, and six sandboxes were enough for that. May all sandboxes of a seat together hold at most 16 streams to one target, with a refusal reason of its own, and may eight texts say so, each as shown: two passages of the invariants and the places that follow from them, the sentence that a refused sandbox reads, the comment beside the audit record, the line in CLAUDE.md, a dated note in the gortyn/phase-5 record, and the changelog?
- **Decision:** Yes to the limit of 16, to the reason `mesh_target_stream_limit` and to all eight texts, as shown.
- **Why:** The operator gave no reason. What was shown: the limit of 32 MiB on a connection brought this in, and `main` does not have it; 16 leave the host's own SSH 7 of the 23 full streams that do no harm. What stays was shown too: four sandboxes can take all 16 places; the host's own `ssh` clients have no such limit, so 24 suspended ones still hold up the rest; and the name of the reason is permanent once it is merged.
- **Supersedes:** none; the clause on six sandboxes in rr-operator-mesh-unread-1 is no longer true, and its text is replaced.

### rr-operator-mesh-unread-1 — the limits of a mesh connection in the normative texts

- **Date:** 2026-12-24
- **Decided by:** operator
- **Status:** in force
- **Question:** A mesh endpoint now sets its own QUIC limits for every connection, and an ssh stream's open frame has a limit of 4 KiB. May the normative texts say so, each as shown: a paragraph in the invariants, the two tests that pin it, a line in `.claude/rules/mesh.md`, a clause that six sandboxes that do not read can hold up all other SSH from the seat to the same target, and a sentence on the open frame in the entry of `proxenos/ssh/1`?
- **Decision:** Yes to all five, as shown.
- **Why:** Until now a mesh endpoint set no limit of its own on what a whole connection may hold unread. The limit has a side effect that the texts name: sandboxes that do not read their streams can use up the shared 32 MiB.
- **Supersedes:** none
