| Id | Date | Decision |
|---|---|---|
| rr-pairing-review-2 | 2026-12-17 | Operator: a serving machine presents a transport key made for the pair, never its mesh key. With it, the review's citation and wording fixes to future/0329. [§](#rr-pairing-review-2--a-serving-machine-presents-a-per-pair-transport-key) |
| rr-pairing-plan-1 | 2026-12-17 | Operator: the reviewers' challenges to the pairing shape are decided: the words are bound to the attempt; a join refuses while a pair is held; pairing is one-way with the role in the entry and one peer per machine for now; paired pools route like fleet pools, except that a local candidate wins a tie for the same model id. A build must announce a serving machine under an opaque, rotating name derived from the pair, and the role is chosen in the pairing flow. [§](#rr-pairing-plan-1--the-challenges-to-the-pairing-shape-are-decided) |
| rr-pairing-note-4 | 2026-12-17 | Partly superseded by rr-pairing-plan-1. Operator: future/0329 is written in the agreed pairing shape: an action with a short window at both machines, approved with eight words at each; the pair list as the only standing state; pairing and phone-rooted membership exclude each other; no `config.toml` key. A standing setting is recorded as the alternative rejected. [§](#rr-pairing-note-4--future0329-is-written-in-the-agreed-pairing-shape) |
| rr-pairing-note-2 | 2026-12-17 | Spent. Operator: the pairing note (future/0329) is drafted before the public switch, in parallel with the user note on mesh keys, and never gates the switch. |

### rr-pairing-review-2 — a serving machine presents a per-pair transport key

- **Date:** 2026-12-17
- **Decided by:** operator (the per-pair key); arbiter (the three text fixes)
- **Status:** in force
- **Question:** The PR's review found that the discovery-privacy requirement hides only the announcement: a stranger who dials the announced address reaches the handshake, which shows the serving machine's key. Should the note record this and leave it open, or require a key made for the pair? The review also found three smaller faults in future/0329: the pair list's size, the citation for the join's root refusal, and the ADR 0017 citation's older channel name.
- **Decision:**
  - (operator) a serving machine presents a transport key made for that pair, never its mesh key;
  - (arbiter) the pair list holds at most two entries, one each way;
  - (arbiter) the base join's root refusal is cited at the join's install check, and the startup dispatch stays cited for the shared exclusion;
  - (arbiter) the ADR 0017 citation notes the channel's earlier ALPN and that the fleet operations moved to stoa.
- **Why:** A rotating announcement name hides only the announcement, and the handshake shows the serving key to anyone who dials. At the serving handshake a per-pair key keeps the machine's mesh key from strangers and differs between pairs; it stays the same for the pair's life, so whether it rotates, or the handshake hides it, is left to the build, as is which key the pairing window presents.
- **Supersedes:** none

### rr-pairing-plan-1 — the challenges to the pairing shape are decided

- **Date:** 2026-12-17
- **Decided by:** operator (four challenges and the two build requirements); arbiter (the standing setting is not re-asked; on macOS, pairing waits for native discovery or a fixed address)
- **Status:** in force
- **Question:** Four reviews of future/0329 challenged six parts of the pairing shape: whether the words should be bound to the attempt; whether a standing setting is needed; whether a join drops pairings or refuses; how a Mac finds its peer with no relay and no setting; whether a paired host can attract routing; and how many pairs a machine holds, serving in which direction. Asked after: how a serving machine avoids advertising itself to strangers on a shared network, and where the choice to serve is made.
- **Decision:** The operator decided four of them, and the arbiter ruled on two:
  - the words cover both machines' keys, the roles and fresh values from both sides of the attempt, and each side proves it holds its capability key;
  - a join refuses while the machine holds a pair;
  - pairing is one-way, with the role (serves or uses) in the pair entry; service both ways is two entries; a machine pairs with one peer for now;
  - paired pools route like fleet pools, except that a local candidate wins a tie for the same model id; there is no pair-qualified naming, so ADR 0018's namespace stands;
  - (arbiter) the earlier choice of no standing setting is not re-asked, since one-way entries give a client-only machine;
  - (arbiter) on macOS, pairing waits for native discovery or a fixed address, with no shape change.

  The operator then set two requirements for a build:
  - a serving machine announces under an opaque name derived from the pair that changes over time, so strangers on the network see no named Proxenos machine; its presence can still be seen;
  - the person picks serve or use while pairing, and the serving side shows a notice about advertising then; there is no first-launch choice and no config key, since the pair entry's role is the switch. Advertising only on trusted networks was not chosen.
- **Why:** The operator chose after the reviews' challenges were set out with their costs: words bound to the attempt cannot be precomputed against a known target; a join that refuses never deletes state it does not own; one-way keeps a machine that only uses models from listening or advertising, and two-way stays possible as two entries; one pair, with a local candidate winning a tie, keeps pools of different owners from mixing and leaves ADR 0018 unchanged.
- **Supersedes:** rr-pairing-note-4 (in part: the words are no longer the existing key-binding words, and a join refuses rather than dropping pairings)

### rr-pairing-note-4 — future/0329 is written in the agreed pairing shape

- **Date:** 2026-12-17
- **Decided by:** operator
- **Status:** partly superseded by rr-pairing-plan-1
- **Question:** Should the pairing note state the pairing shape as agreed, or leave the shape as a fourth open question beside the admission exception, the service id and the requester kind?
- **Decision:** The note states the shape:
  - pairing is an action run at both machines within a short window, and a person at each machine approves it with eight words;
  - the pair list is the only standing state: an empty list accepts nothing, and listing and removing pairs is the off switch;
  - pairing and phone-rooted membership exclude each other: a machine with a root refuses to pair, and a join drops every pairing;
  - pairing adds no `config.toml` key, and a standing opt-in or opt-out setting is written as the alternative rejected.
  The three questions stay open in the note, each with its pros and cons, and reviewers may challenge the shape.
- **Why:** The operator's pick between writing the shape in and leaving it as a fourth open question; the ruling records no further reason.
- **Supersedes:** none
