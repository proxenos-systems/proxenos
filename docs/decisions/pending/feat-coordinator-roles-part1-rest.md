| Id | Date | Decision |
|---|---|---|
| rr-operator-coord-notes-1 | 2026-12-25 | Operator: approved eight dated notes in four closed gortyn records and ADR 0029: a lost capability key ends a served connection too, and the bound on refusal rows counts 47 reasons. [§](#rr-operator-coord-notes-1--dated-notes-in-the-older-records-on-a-lost-capability-key) |
| rr-operator-dist-18-notes-1 | 2026-12-25 | Operator: approved two dated notes for the rest of coordinator roles part 1, one under DIST-18 and one in the gortyn phase-6 record. [§](#rr-operator-dist-18-notes-1--two-dated-notes-beside-the-rest-of-coordinator-roles-part-1) |
| rr-operator-dist-18-words-1 | 2026-12-25 | Operator: approved eight text changes in the invariants and the mesh rules file for the rest of coordinator roles part 1: seven counts and one new sentence. [§](#rr-operator-dist-18-words-1--the-texts-of-the-rest-of-coordinator-roles-part-1) |
| rr-operator-e1-name-2 | 2026-12-25 | Operator: the denial reason for a missing capability key (rr-coord-p1-e-1) is named `no_capability_key`, with an approved sentence for the one who reads it. [§](#rr-operator-e1-name-2--the-name-and-the-sentence-of-the-reason-for-a-missing-key) |
| rr-dist-18-label-1 | 2026-12-25 | Arbiter (provisional, pending the PR's review rounds): a seat that loses its own capability key also closes what it served under a grant; its log names its own missing key and the peer reads `revoked`. [§](#rr-dist-18-label-1--what-a-seat-without-a-key-says-when-it-closes-what-it-served) |

### rr-operator-coord-notes-1 — dated notes in the older records on a lost capability key

- **Date:** 2026-12-25
- **Decided by:** operator
- **Status:** in force
- **Question:** The review of #1087 found that older texts give a wrong account of this work. ADR 0029 and four closed gortyn records name a left-out grant, an expiry and a lost membership as the only causes that close a served connection, and read `revoked` as a lost membership. The phase-4 record derives its bound on refusal rows from 41 reasons. May each place get a dated note?
- **Decision:** Yes, all eight as shown. Seven say that a lost capability key, a seat's own or its peer's, ends a served connection too, and what the two logs then say. One gives the bound again with 47 reasons. No old text is changed.
- **Why:** The reason shown: a closed phase's record and an ADR change only with the operator's yes by name, and someone who follows them would look for a removed member or a lapsed certificate and find neither.
- **Supersedes:** none

### rr-operator-dist-18-notes-1 — two dated notes beside the rest of coordinator roles part 1

- **Date:** 2026-12-25
- **Decided by:** operator
- **Status:** in force
- **Question:** Two places outside the normative texts describe what this work changes: the gate line DIST-18 in `docs/prds/release-readiness/README.md`, and the counts of denial reasons in the closed phase record `docs/prds/gortyn/phase-6-touch-approval.md`. May each get a dated note?
- **Decision:** Yes, both as shown. The note under DIST-18 says that the rest of part 1 is built, and that the line stays open until every build an outside tester gets holds it. The note in the phase record gives the five counts with `no_capability_key` in them. Neither changes the text it stands beside.
- **Why:** The reason shown: a gate line and a closed phase's record change only with the operator's yes by name, and without the notes both would describe an earlier state.
- **Supersedes:** none

### rr-operator-dist-18-words-1 — the texts of the rest of coordinator roles part 1

- **Date:** 2026-12-25
- **Decided by:** operator
- **Status:** in force
- **Question:** The new denial reason (rr-operator-e1-name-2) makes seven sentences with counts wrong, five in `docs/architecture/invariants.md` and two in `.claude/rules/mesh.md`. The close of what a keyless seat served under a grant (rr-dist-18-label-1) stands in no approved sentence. May the texts change?
- **Decision:** Yes, as shown. The counts follow the new reason, and with them the stated bound on refusal rows goes from 55.2 to 56.4 a second. The rule on a member with no capability key gains one sentence: a connection that a keyless seat serves under a grant loses that cover and closes on the same sweep, except an SSH connection under the `audit` posture, and it says what the log and the peer read. The other sentences of the change are those approved by name in rr-coord-p1-approve-1.
- **Why:** The reason shown: without the changes the texts would state wrong counts and leave out a close that the code makes.
- **Supersedes:** none

### rr-operator-e1-name-2 — the name and the sentence of the reason for a missing key

- **Date:** 2026-12-25
- **Decided by:** operator (the name, the sentence and the comment beside the `grant.denied` record)
- **Status:** in force
- **Question:** rr-coord-p1-e-1 picked a denial reason of its own for a missing capability key and gave it no name. Each registered reason also needs one sentence for the reader inside a sandbox, which was not so when the choice was made. What are the two?
- **Decision:** The reason is `no_capability_key`. The sentence says that a seat in the request has no capability key in the fleet membership, so no grant can apply, and to ask one's user. The comment that lists the reasons gains the name and counts eighteen.
- **Why:** The reasons shown: it follows the pattern of the other reasons and uses the words that the phone uses. The sentence names no end, because it can be read on either seat, and either one may lack the key. A first proposal, `keyless_member`, was sent back for a better name.
- **Supersedes:** none

### rr-dist-18-label-1 — what a seat without a key says when it closes what it served

- **Date:** 2026-12-25
- **Decided by:** arbiter
- **Status:** in force
- **Question:** With rr-coord-p1-g-1 no grant covers anything on a seat that has lost its own key. So its sweep also closes the SSH-agent connections on which it had served a key and, except under the `audit` posture, where no SSH connection is closed for want of a grant, the SSH connections on which it had admitted a service, although keyed peers dialed them. With which reason?
- **Decision:** The seat's log says `keyless(local)`. The peer reads close code 2 with `revoked`, as a keyless peer does. The bytes that name the dialer stay for connections that this seat dialed. Where several causes hold, the seat's own membership is named first, then its own key, and only then the grant.
- **Why:** `grant-revoked` is kept for a grant that was left out, and the membership has not ended, so the two existing reasons would be false in the seat's log. The accepted reason (rr-coord-p1-reason-render-1) has one rendering for each end that can lack the key, and this is the local end. A closed peer learns that it is out and not why.
- **Supersedes:** none
