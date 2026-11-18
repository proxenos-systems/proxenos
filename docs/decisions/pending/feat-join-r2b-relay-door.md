| Id | Date | Decision |
|---|---|---|
| rr-door-already-current-1 | 2026-11-17 | Operator: the door emits a third event, `door_already_current`, at `debug` and in the opt-in sink, naming the submitter's endpoint and the slot. [§](#rr-door-already-current-1--a-third-door-event-for-already-current) |
| rr-door-reclaim-1 | 2026-11-17 | Arbiter, provisional pending the review rounds: owed t9/47's reclaim bound is a prune-pending mark, N = 2 ticks, never waiting under the registry lock; it fails closed, refusing only intakes on a slot already due for reclaim. [§](#rr-door-reclaim-1--the-reclaim-bound-is-a-prune-pending-mark) |
| rr-door-cap-reread-1 | 2026-11-17 | Operator: the relay re-reads the per-source cap's setting on SIGUSR1, which touches nothing else; SIGHUP keeps its meaning. [§](#rr-door-cap-reread-1--the-cap-is-re-read-on-sigusr1) |
| rr-door-events-1 | 2026-11-17 | Operator: the snapshot door's two event names are `door_installed` and `door_refused`, at `debug`, and a door install's source value is `door`. [§](#rr-door-events-1--the-doors-event-names-and-source-value) |
| rr-door-wire-1 | 2026-11-17 | Operator: the snapshot door's wire format, as the build proposed it, is permanent once a released seat speaks it; any change is a new protocol name. [§](#rr-door-wire-1--the-doors-wire-format) |
| rr-door-cap-shared-1 | 2026-11-17 | Operator: machines behind one address share the per-source allowance, and the relay operator's documentation says so. [§](#rr-door-cap-shared-1--machines-behind-one-address-share-the-allowance) |
| rr-door-debug-defer-1 | 2026-11-17 | Operator: the door's debug lines name the endpoint and the slot only; the source address on them, where they go, the switch and their retention are deferred to owed t9/53. [§](#rr-door-debug-defer-1--debug-lines-name-the-endpoint-and-the-slot-only) |
| rr-door-cap-setting-1 | 2026-11-17 | Operator: the per-source cap is a relay setting of its own, separate from the door's table, with its own off, changeable without a new build. [§](#rr-door-cap-setting-1--the-per-source-cap-is-its-own-relay-setting) |
| rr-door-approve-1 | 2026-11-17 | Operator: the join ceremony's relay door (plan 2) is approved as behaviour in form 2b, the door under its own key. [§](#rr-door-approve-1--the-relay-door-approved-as-behaviour-form-2b) |

### rr-door-already-current-1 — a third door event, for "already current"

- **Date:** 2026-11-17
- **Decided by:** operator, first-hand in the arbiter's tab
- **Status:** in force
- **Question:** The door's two approved event names cover an install and a refusal. Plan 2 says one line per decision, so the third answer, "already current", had no line. Add one?
- **Decision:** Yes. The door emits `door_already_current`, at `debug` and in the opt-in sink, naming the submitter's endpoint and the slot, like the other two.
- **Why:** Every decision then has its line, so a diagnosis with debug on sees all of them.
- **Supersedes:** none

### rr-door-reclaim-1 — the reclaim bound is a prune-pending mark

- **Date:** 2026-11-17
- **Decided by:** arbiter (its PROCEED of the build's plan), provisional pending the review rounds
- **Status:** in force
- **Question:** Owed t9/47 asks for a bound on reclaiming a hosted slot whose decision lock is held at every prune tick, from three candidates: a count of skipped ticks and then a bounded wait under the registry lock; a prune-pending mark that refuses new intakes; or a wait outside the registry lock. Which?
- **Decision:** The prune-pending mark. A tick that finds a slot due for reclaim but busy marks it; while marked, every new intake on it refuses as detached before it takes the decision lock; the next tick reclaims it, so N = 2 ticks. Prune never waits under the registry lock. It fails closed: the only intakes refused are on a slot already due for reclaim.
- **Why:** It bounds reclaim without letting one tenant's decision stall every other tenant's admission, and its only refusals fall on a slot that is about to be reclaimed anyway.
- **Supersedes:** none

### rr-door-cap-reread-1 — the cap is re-read on SIGUSR1

- **Date:** 2026-11-17
- **Decided by:** operator, first-hand in the arbiter's tab
- **Status:** in force
- **Question:** The per-source cap must be changeable without a new build. Re-reading it on SIGHUP would also clear every mesh's epoch floor, the replay guard, since SIGHUP already does that; a restart clears the floors too and drops every connection. How is the cap changed?
- **Decision:** The relay re-reads the cap's setting on SIGUSR1, and that signal touches nothing else. SIGHUP keeps its existing meaning. The relay operator's documentation names the signal, says that the log line showing the new value is the only confirmation, says that SIGHUP and a restart both clear the replay floors, and warns that SIGUSR1 sent to a binary older than the cap terminates it. Wiring `systemctl reload` to it is the box's own unit-file change, not this build's.
- **Why:** Retuning a connection limit must not silently drop a replay guard for every mesh on the box.
- **Supersedes:** none

### rr-door-events-1 — the door's event names and source value

- **Date:** 2026-11-17
- **Decided by:** operator
- **Status:** in force
- **Question:** The door's build had to name the events its decisions emit in the relay's operational event stream, and the source value that tells a door install from a member's publish. What are they?
- **Decision:** `door_installed` and `door_refused`, both at `debug`, and the source value `door`, as the build proposed.
- **Why:** The names are part of the relay's event stream that operators read, so they were settled as text before the build shipped them.
- **Supersedes:** none

### rr-door-wire-1 — the door's wire format

- **Date:** 2026-11-17
- **Decided by:** operator
- **Status:** in force
- **Question:** The door's first-run vehicle used a placeholder wire. What does the door speak?
- **Decision:** The vehicle's format, adopted as it was. The request is a big-endian `u16` voucher-token length, the token, then the signed snapshot's bytes. The answer is one byte, `0x01` for installed and `0x02` for already current. Every refusal is the connection closed with one fixed application code, 7, and an empty reason. Once a released seat speaks it, it is permanent; any change takes a new protocol name.
- **Why:** A wire a seat speaks cannot change under the same protocol name, so it was fixed before the first seat could speak it.
- **Supersedes:** none

### rr-door-cap-shared-1 — machines behind one address share the allowance

- **Date:** 2026-11-17
- **Decided by:** operator
- **Status:** in force
- **Question:** The per-source cap counts a source as one IPv4 address or one IPv6 /64, so machines behind one address share one allowance. Is that acceptable, and what does it require?
- **Decision:** Yes, and it is documented. The proposal for the cap's default covers several machines behind one address, by a run or a stated calculation. A run checks whether a seat's connection to the coordinator is counted at all. The ADR's recorded basis for the default, the relay operator's documentation of the cap's key, and the PR's stated limits each say that machines behind one address share the allowance, and what a refusal looks like from the client.
- **Why:** A shared allowance is the cost of a cap that a single machine cannot dodge by changing its port; operators need to know it when they set the number.
- **Supersedes:** none

### rr-door-debug-defer-1 — debug lines name the endpoint and the slot only

- **Date:** 2026-11-17
- **Decided by:** operator
- **Status:** in force
- **Question:** The door's decision lines are a diagnosis aid at `debug`, off by default. What may they carry in this build?
- **Decision:** The submitter's endpoint and the slot, and nothing that names a source address. The source address, where the lines go, the switch that turns them on and how long they are kept are deferred to owed t9/53, due before the door serves testers.
- **Why:** Adding an address to a relay's log reopens the relay's retention position; that is settled on its own, not inside the door's build.
- **Supersedes:** none

### rr-door-cap-setting-1 — the per-source cap is its own relay setting

- **Date:** 2026-11-17
- **Decided by:** operator
- **Status:** in force
- **Question:** Where does the per-source connection cap live in the relay's configuration?
- **Decision:** A relay setting of its own, separate from the door's table, with its own off, and changeable without a new build. It covers the box's coordinator endpoint whether or not the door runs. Its default, and what an absent key means, are proposed by the build from its measurements and decided by the operator.
- **Why:** The cap also changes a live path, the coordinator every relay box runs, so it must be tunable and switchable apart from the door.
- **Supersedes:** none

### rr-door-approve-1 — the relay door approved as behaviour, form 2b

- **Date:** 2026-11-17
- **Decided by:** operator
- **Status:** in force
- **Question:** Plan 2 of the join ceremony proposes a door on hosted relays that takes a newer signed member list from a machine that list names. Is it approved, and in which form?
- **Decision:** Approved as behaviour, from the plain words given with each normative text, in form 2b: a separate endpoint under the door's own key, a member of no mesh. The ADR 0028 amendment, the invariant, the rule-file headline and the protocol registry row land word for word, with the arbiter's line check. Rule 8 (the transport's memory of refused machines) stays open until three more measurements.
- **Why:** The form under its own key never changes what a member's endpoint dials, and every forgotten step fails closed to the by-hand copy.
- **Supersedes:** none
