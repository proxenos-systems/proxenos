| Id | Date | Decision |
|---|---|---|
| rr-878-reverified-1 | 2026-11-25 | Arbiter: the record pins the stoa rename touched are re-verified by trailers on the next stoa commit: mechanical for renames, identifiers, doc and failure-message text; the operator-ruling form, with the date of the ruling that moved it, for a pin whose expected value is a registered string that moved. |
| rr-stoa-agent1-retired-1 | 2026-11-25 | Operator: after the ssh-agent rename, `proxenos/agent/1` is retired: never bound again. The registry wording stays the operator's, by name. [§](#rr-stoa-agent1-retired-1--proxenosagent1-is-retired-after-the-rename) |
| rr-stoa-audit-wording-1 | 2026-11-25 | Operator: approved by name the audit-kind texts of the stoa move: the registered count rises to 63 with the two new fleet-operation kinds; the two kinds they replace are retired, still registered and counted so their rows decode; and a retired kind is written by no code path and its name is never reused. |
| rr-stoa-batch1-1 | 2026-11-25 | Operator: approved by name the six registry rows in the mesh crate's two tables that the stoa move changes; the `proxenos/a2a/1` and `a2a` rows read unbound and record the move as a correction of a mis-implementation, with the registry still append-only. |
| rr-stoa-batch2-1 | 2026-11-25 | Operator: approved by name the two registry rows in the mesh crate's ALPN table that the ssh-agent rename changes; the old name's row reads retired. |
| rr-stoa-batch4-2 | 2026-11-26 | Operator: approved by name the normative and registry wording of the stoa move in the invariants, the agent guide, the mesh rules and the sandboxing deep-dive, a note on the fleet inference ADR, and a note in the earlier mesh phase records; the old channel reads unbound, the old ssh-agent name retired. |
| rr-stoa-batch4-3 | 2026-11-26 | Operator: the note on the fleet inference ADR counts the old channel's mentions in its body instead of citing their line numbers, which the note itself would shift. |
| rr-stoa-c3-shape-2 | 2026-11-25 | Operator: the ssh-agent rename also moves the mesh tenant's two modules, its vectors directory and its end-to-end test file to the new name. Arbiter: no test that a closed record names is renamed, so those records' pins stay guarded. |
| rr-stoa-cutover-window-1 | 2026-11-25 | Operator: the date of the stoa cutover sitting is picked once the stoa change has its merge clear; it is not the day of the grant re-issue sitting, and it is done before 2026-12-20. [§](#rr-stoa-cutover-window-1--the-cutover-sittings-date-is-picked-at-the-merge-clear) |
| rr-stoa-gortyn-note-1 | 2026-11-26 | Operator: approved by name one note in the header of the factor-grant generation's phase plan, saying its ssh-agent tenant and config key were renamed; its phase records are left as written. |
| rr-stoa-guard-gap-1 | 2026-11-26 | Arbiter: the test the retired-kind rule names as its check must have no known hole, so it refuses any line that names a retired payload type, not only a construction of it; one test-only follow-up commit closes it. |
| rr-stoa-guard-gap-2 | 2026-11-26 | Arbiter: the follow-up proceeds on its plan; outside the audit crate a retired payload type is named only on a line that decodes it, never through an import. |
| rr-stoa-naming-1 | 2026-11-25 | Operator: `docs/naming.md` gains no line for `stoa`; it covers the product name and the generation codenames, and names no component. |
| rr-stoa-pin-trailers-1 | 2026-11-25 | Operator: a test pin whose only change is a registered string their fleet-channel ruling moved is re-verified in the operator-ruling form, citing that ruling's date. |
| rr-stoa-plan3-1 | 2026-11-25 | Arbiter: the stoa build proceeds on its plan v3 and two addenda (merge order and push pattern), provisionally until the review round: the shared outbound-call error type is renamed for the mesh as a whole and the rename of ssh-agent names stops at the mesh tenant's; a test pins that a retired audit kind is never written again; a test pins the outbound call's connection close; a seat also refuses the old ssh-agent name at negotiation; the prose sweep is a record text of this change, with a script-written hit list. |
| rr-stoa-sweep-1 | 2026-11-26 | Arbiter: the stoa prose sweep is recorded in the shape of the earlier sweep record, under the run transcripts; open tracked items that cite a renamed path or identifier are rewritten to the new name, each cited range re-checked to point at the same code. |
| rr-stoa-sweep-2 | 2026-11-26 | Spent. Arbiter: accepted the correction of the sweep record's classes, each class that credits the stoa change assigned from the change's diff and not from a keyword in the line, with the record regenerated and one more fast gate run at the corrected tree. |

### rr-stoa-agent1-retired-1 — `proxenos/agent/1` is retired after the rename

- **Date:** 2026-11-25
- **Decided by:** operator
- **Status:** in force
- **Question:** The ssh-agent forwarding channel moves from `proxenos/agent/1` to `proxenos/ssh-agent/1`, and the registry is append-only. Is the old string retired (never bound again) or left unbound for later reuse, as `proxenos/a2a/1` is?
- **Decision:** Retired: never bound again. A seat on an older build can then never reach a different protocol under that name. The wording of the registry entry comes to the operator by name with the build.
- **Why:** The operator took the recommended option and gave no reason of their own.
- **Supersedes:** none

### rr-stoa-cutover-window-1 — the cutover sitting's date is picked at the merge clear

- **Date:** 2026-11-25
- **Decided by:** operator
- **Status:** in force
- **Question:** The stoa change ends in a cutover sitting the operator runs on every seat. When: which dates, given that the standing grants lapse on 2026-12-20 and a grant re-issue sitting is owed before then?
- **Decision:** The date is picked once the change has its merge clear, because the merge date is not known yet. The sitting is not held on the day of the grant re-issue sitting, and it is done before 2026-12-20.
- **Why:** The operator took the recommended option and gave no reason of their own.
- **Supersedes:** none
