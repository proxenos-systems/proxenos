| Id | Date | Decision |
|---|---|---|
| rr-coord-roles-cited-1 | 2026-12-17 | Spent. Arbiter: #864's proof batch is accepted as run. Its one difference, nextest's LEAK mark on a passing test of the `proxenos-mesh` control, stands as a stated difference, with no rerun. |
| rr-coord-roles-m4-14 | 2026-12-16 | Spent. Arbiter: in #864's proof batch, every row for a `proxenos-ipc` doctest, the control included, also makes `mesh` a default feature in its patch, because `discriminate-doc` takes no features. The record says the control is off the head by that line, and the suite's gap is owed as t9/145. |
| rr-coord-roles-refusal-log-1 | 2026-12-16 | Operator: a peer the mesh layer refuses leaves one log warning per connection, until it is admitted again, and no audit row, at every door. [§](#rr-coord-roles-refusal-log-1--a-refused-peer-leaves-a-log-warning-and-no-audit-row) |
| rr-coord-roles-c4-3 | 2026-12-16 | Arbiter, approved by the operator: the check is a wrapper the supervisor puts around each handler, and the handler traits keep their signatures. A serving loop goes on after a refusal. [§](#rr-coord-roles-c4-3--the-check-is-a-wrapper-and-a-serving-loop-goes-on-after-a-refusal) |
| rr-coord-roles-m2-plan-2 | 2026-12-16 | Arbiter (provisional, pending the PR's review rounds): the mesh layer asks the installed set at every request a seat serves and at every answer it sends itself. A `test-seams` feature on `proxenos-mesh` was allowed for the daemon's tests and proved unnecessary. A refused request gets no answer and the sweep closes the connection. [§](#rr-coord-roles-m2-plan-2--every-request-a-seat-serves-asks-the-installed-set-again) |
| rr-coord-roles-m2-plan-1 | 2026-12-16 | Arbiter (provisional, pending the PR's review rounds): milestone 2's re-plan proceeds. An outbound stoa or inference connection waits for the supervisor's yes before it opens a stream, and that wait also ends when the supervisor's queue closes; registration inserts, checks the installed set, then starts tasks, in that order, on every protocol; a raw endpoint getter, if one is kept, sits behind its own feature that no workspace crate enables, never behind `test-seams`. [§](#rr-coord-roles-m2-plan-1--an-outbound-request-waits-for-registrations-yes-and-no-task-starts-before-the-check) |
| rr-coord-roles-registrar-1 | 2026-11-17 | Operator: the registrar is compiler-enforced: binding returns the transport with its Registrar; the take-once form is withdrawn. [§](#rr-coord-roles-registrar-1--binding-returns-the-transport-with-its-registrar) |
| rr-coord-roles-plan-1 | 2026-11-17 | Arbiter (provisional, pending the PR's review rounds): the coordinator-roles part 1 build carries its PRD onto its branch in the first commit, byte-identical to the design branch at `bee63571`, so the per-item close texts and the evidence record have a home on `main`; the three ranges the operator approved by name must hash the same at every later head, and the close text goes in a new section. [§](#rr-coord-roles-plan-1--the-design-travels-with-the-build-and-its-approved-ranges-do-not-move) |
| rr-coord-roles-c-1 | 2026-11-17 | Operator: part 1's choice C is coordination only: a seat dials a keyless member, and a keyless seat dials, for `proxenos/coord/1` alone; at milestone 4 the invariant and the headline drop their C brackets whole. [§](#rr-coord-roles-c-1--a-keyless-member-is-dialled-for-coordination-only) |
| rr-coord-roles-m1-batch-1 | 2026-11-17 | Spent. Arbiter (provisional, pending the PR's review rounds): milestone 1's arm list for the verifier's splice batch is accepted, with two pin tasks set: a literal pin for both keyless close-reason constants, each with its own splice, and the keyless-peer pins asserting the refusal they expect rather than accepting any dial error. |

### rr-coord-roles-refusal-log-1 — a refused peer leaves a log warning and no audit row

- **Date:** 2026-12-16
- **Decided by:** operator
- **Status:** in force
- **Question:** The mesh layer now refuses a peer the installed set refuses before the code that writes the audit row of a denied request. Does the refusal get an audit row of its own, or a log line?
- **Decision:** A log line. A refused peer leaves one warning per connection, until it is admitted again, and no audit row, at every door: stoa, inference, SSH and the SSH agent. This narrows gortyn/phase-4's locked decision 8. The texts that promise a row get dated corrections with this PR's other normative texts.
- **Why:** The operator recorded no reason of their own.
- **Supersedes:** none

### rr-coord-roles-c4-3 — the check is a wrapper, and a serving loop goes on after a refusal

- **Date:** 2026-12-16
- **Decided by:** arbiter; approved by the operator
- **Status:** in force
- **Question:** I1's text puts the proof in the handler traits' signatures. May a wrapper hold it instead? And does a serving loop end when a request is refused?
- **Decision:**
  1. The wrapper, as a named deviation from I1. The supervisor wraps each handler when it starts and keeps no raw one. The wrapper makes the call itself, with the admission's own peer and set. An agent session is wrapped too. An admission serves one request and cannot be copied.
  2. The claim is stated at its size: the compiler holds the mesh crate's serving loops to the check, not code outside the crate that built the handler.
  3. The loop goes on. A peer whose certificate is renewed before the next tick keeps its connection and is served again. The coordinator's own close of a removed member on an epoch change stays.
- **Why:** The wrapper gives the serving loops the same guarantee without changing every implementer and fixture. Ending the loop would leave a connection that the sweep keeps with nothing serving it.
- **Supersedes:** none

### rr-coord-roles-m2-plan-2 — every request a seat serves asks the installed set again

- **Date:** 2026-12-16
- **Decided by:** arbiter
- **Status:** in force
- **Question:** Choice I1 asks for an admission at every service boundary. What does a refused peer get, which sends need an admission of their own, and what happens when the set cannot be read?
- **Decision:**
  1. The check asks the sweep's own decision, at the wall clock, under the lock an install writes through. It is not a second copy of the rule.
  2. A refused request gets no answer. The connection stays the sweep's to close, so one place names the reason. The caller sees its ordinary unreachable error, and an agent stream ends as `mesh_closed`.
  3. The agent stream's idle ticker takes no admission of its own. The PRD lets a progress frame of an admitted request use that request's admission, and the ticker is read as progress of the admitted open. Every message on the stream still asks.
  4. A poisoned lock refuses, with a log line that says so.
  5. The bounds on streams stay where they were; only the answers moved behind the check.
  6. A certificate that lapses with no install is refused at once, and its connection closes at the next tick.
- **Why:** One decision in one place cannot drift from the sweep. An answer to a peer the set refuses would tell it something, and would give the close a second author.
- **Supersedes:** none

### rr-coord-roles-m2-plan-1 — an outbound request waits for registration's yes, and no task starts before the check

- **Date:** 2026-12-16
- **Decided by:** arbiter
- **Status:** in force
- **Question:** The milestone 2 re-plan at today's `main`: in what order do a connection's registration, the installed-set check and the first use of the connection run, what does an outbound request wait on, and where may a raw endpoint getter live once the seat's transport stops offering one?
- **Decision:** The plan as proposed, with these answers:
  1. An outbound stoa or inference connection registers with the supervisor and opens no stream until registration answers yes. The wait also ends when the supervisor's queue closes, as the SSH leg's does.
  2. Registration inserts the connection, checks it against the installed set, and only then starts a task for it, on every protocol.
  3. What the status listing shows for a peer known only by an outbound stoa call is stated in the commit and pinned. The pin for a refused presence connection also shows that no registry entry is left and that no connection is reported.
  4. If a raw endpoint getter is kept for the spikes, it sits behind a feature of its own that no workspace crate enables, not behind `test-seams`. No `compile_fail` guard rests on an item `test-seams` exposes.
- **Why:** The supervisor closes its queue before it drains its tasks, so a wait on the answer alone could hold up a shutdown. Inserting before the check keeps a sweep able to see the connection in between. The daemon's dev-dependencies turn `test-seams` on, so the workspace's doctest run would compile a getter placed behind it, and the guard against that getter could not hold.
- **Supersedes:** none

### rr-coord-roles-registrar-1 — binding returns the transport with its registrar

- **Date:** 2026-11-17
- **Decided by:** operator
- **Status:** in force
- **Question:** The PRD's choice H1 lets registration alone turn an accepted connection into a usable one. How does the supervisor come to hold that right: does the transport hand it out once, on request, checked while running, or does the compiler enforce it?
- **Decision:** The compiler enforces it. Binding returns the transport together with its registrar. The form in which the registrar is taken once, at run time, is withdrawn.
- **Why:** Whoever binds holds the registrar from the start, so there is no moment without a holder and nothing to check while running. The size of the rewrite did not count against it.
- **Supersedes:** none

### rr-coord-roles-plan-1 — the design travels with the build and its approved ranges do not move

- **Date:** 2026-11-17
- **Decided by:** arbiter
- **Status:** in force
- **Question:** Where do the build's close texts and evidence record live, and what keeps the approved texts unchanged?
- **Decision:** The build carries its PRD onto its branch in the first commit, byte-identical to the design branch at bee63571. The three ranges the operator approved by name must hash the same at every later head. The close text goes in a new section.
- **Why:** So the per-item close texts and the evidence record have a home on main.
- **Supersedes:** none

### rr-coord-roles-c-1 — a keyless member is dialled for coordination only

- **Date:** 2026-11-17
- **Decided by:** operator
- **Status:** in force
- **Question:** Which connections may a seat still make to a keyless member, and a keyless seat make: coordination only, or the join door's protocol too?
- **Decision:** Coordination only, proxenos/coord/1 alone. At milestone 4 the invariant and the headline drop their C brackets whole.
- **Why:** It follows from the join door form the design picked, and the arbiter recommended it.
- **Supersedes:** none
