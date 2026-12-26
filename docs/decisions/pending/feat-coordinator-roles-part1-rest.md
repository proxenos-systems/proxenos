| Id | Date | Decision |
|---|---|---|
| rr-operator-e1-name-2 | 2026-12-25 | Operator: the denial reason for a missing capability key (rr-coord-p1-e-1) is named `no_capability_key`, with an approved sentence for the one who reads it. [§](#rr-operator-e1-name-2--the-name-and-the-sentence-of-the-reason-for-a-missing-key) |
| rr-dist-18-label-1 | 2026-12-25 | Arbiter (provisional, pending the PR's review rounds): a seat that loses its own capability key also closes what it served under a grant; its log names its own missing key and the peer reads `revoked`. [§](#rr-dist-18-label-1--what-a-seat-without-a-key-says-when-it-closes-what-it-served) |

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
