| Id | Date | Decision |
|---|---|---|
| rr-878-delta1-triage-1 | 2026-11-27 | Spent. Arbiter: the triage of this PR's second review. The retired-kind guard's literal check also covers the audit crate's own file, except its kind constants and its test module, and the guard builds its search strings once; the stoa close test fails when its tap closes before its quiet window ends; the prose sweep's rule for the grant-arming runbook is narrowed to that runbook's dated note and As-run lines. |
| rr-878-final-record-call-1 | 2026-11-27 | Spent. Arbiter: the call on this PR's record pass at its declared final head: four entries of this fragment are corrected to what their sources show, and no further reader or `/review` follows. |
| rr-878-reverified-1 | 2026-11-25 | Spent. Arbiter: the record pins the stoa rename touched are re-verified by trailers on the next stoa commit: mechanical for renames, identifiers, doc and failure-message text; the operator-ruling form, with the date of the ruling that moved it, for a pin whose expected value is a registered string that moved, which the operator then accepted only for a pin whose only change is that string (rr-stoa-pin-trailers-1). |
| rr-878-review1-triage-1 | 2026-11-26 | Partly superseded by rr-arb184-answered-1; rr-arb198-answered-1. Arbiter: the triage of this PR's first review. A config that still holds the old ssh-agent key is refused with a line naming the renamed key, with no alias; the grant-arming runbook is a live procedure, not a phase record, and names the new key and log lines; the mesh's shared call error moves out of the stoa module and its messages say mesh; the retired-kind guard also refuses a retired kind spelled as a string literal; the close test's "nothing else closes" half waits a measured quiet window. The closed phase records' frozen-literal claims stay as written. |
| rr-878-round1-triage-1 | 2026-11-27 | Spent. Arbiter: the triage of the local review round over this PR's fixes for its second review. The prose sweep's wrapper files no line of the grant-arming runbook as a closed record, and its scan for that runbook's dated note is bounded. |
| rr-arb184-answered-1 | 2026-11-27 | Partly superseded by rr-arb198-answered-1. Operator: of three fixes of this PR's first review put to them, the targeted refusal line for a config holding the old ssh-agent key is not built: the old key is unused once the upgrade is done, so the ordinary unknown-field error is enough. The shared call error's messages say mesh, and the grant-arming runbook is corrected as a live procedure, as rr-878-review1-triage-1 ruled. |
| rr-arb198-answered-1 | 2026-11-27 | Spent. Operator: the two capability-key messages name no release milestone; the grant-arming runbook's line says the old run printed the old key's text; the gortyn README's dated note says the phase-4 rollout order for the serving key no longer holds; the guard gets no read-side exception and the close test's quiet window is not changed; no further `/review` on this PR. |
| rr-arb203-answered-1 | 2026-11-27 | Operator: the retired-kind guard's remaining gap is not patched in this change; the audit log's write step is to refuse a retired kind in a follow-up change with its own review, filed as owed t13/105, hardening, not a release gate. [§](#rr-arb203-answered-1--the-audit-logs-write-step-is-to-refuse-a-retired-kind-in-a-follow-up-change) |
| rr-stoa-agent1-retired-1 | 2026-11-25 | Operator: after the ssh-agent rename, `proxenos/agent/1` is retired: never bound again. The registry wording was approved by name afterwards (rr-stoa-batch2-1). [§](#rr-stoa-agent1-retired-1--proxenosagent1-is-retired-after-the-rename) |
| rr-stoa-audit-wording-1 | 2026-11-25 | Operator: approved by name the audit-kind texts of the stoa move: the registered count rises to 63 with the two new fleet-operation kinds; the two kinds they replace are retired, still registered and counted so their rows decode; and a retired kind is written by no code path and its name is never reused. [§](#rr-stoa-audit-wording-1--the-audit-kind-texts-of-the-stoa-move) |
| rr-stoa-batch1-1 | 2026-11-25 | Spent. Operator: approved by name the changes to seven registry rows in the mesh crate's two tables that the stoa move makes, put to them as six items; the `proxenos/a2a/1` and `a2a` rows read unbound, and the `proxenos/a2a/1` row records the move as a correction of a mis-implementation, with the registry still append-only. |
| rr-stoa-batch2-1 | 2026-11-25 | Spent. Operator: approved by name the two registry rows in the mesh crate's ALPN table that the ssh-agent rename changes; the old name's row reads retired. |
| rr-stoa-batch4-2 | 2026-11-26 | Spent. Operator: approved by name the normative and registry wording of the stoa move in the invariants, the agent guide, the mesh rules and the sandboxing deep-dive, a note on the fleet inference ADR, and a note in the earlier mesh phase records; the old channel reads unbound, the old ssh-agent name retired. |
| rr-stoa-batch4-3 | 2026-11-26 | Spent. Operator: the note on the fleet inference ADR counts the old channel's mentions in its body instead of citing their line numbers, which the note itself would shift. |
| rr-stoa-c3-shape-2 | 2026-11-25 | Spent. Operator: the ssh-agent rename also moves the mesh tenant's two modules, its vectors directory and its end-to-end test file to the new name. Arbiter: no test that a closed record names is renamed, so those records' pins stay guarded. |
| rr-stoa-cutover-window-1 | 2026-11-25 | Operator: the date of the stoa cutover sitting is picked once the stoa change has its merge clear; it is not the day of the grant re-issue sitting, and it is done before 2026-12-20. [§](#rr-stoa-cutover-window-1--the-cutover-sittings-date-is-picked-at-the-merge-clear) |
| rr-stoa-gortyn-note-1 | 2026-11-26 | Spent. Operator: approved by name one note in the header of the factor-grant generation's phase plan, saying its ssh-agent tenant and config key were renamed; its phase records are left as written. |
| rr-stoa-guard-gap-1 | 2026-11-26 | Arbiter: the test the retired-kind rule names as its check is strengthened in this change rather than left with a known gap: it refuses any line of a `.rs` file under `crates/`, outside the audit crate's `lib.rs` and any directory named `target`, that names a retired payload type, unless the line decodes it, and not only a construction of it; one follow-up commit closes it. [§](#rr-stoa-guard-gap-1--the-retired-kind-guard-refuses-a-line-under-crates-that-names-a-retired-type) |
| rr-stoa-guard-gap-2 | 2026-11-26 | Arbiter: the follow-up proceeds on its plan; under `crates/`, outside the audit crate's `lib.rs`, a retired payload type is named only on a line that decodes it, never through an import. [§](#rr-stoa-guard-gap-2--under-crates-outside-the-audit-crates-librs-a-retired-payload-type-is-named-only-on-its-decode-line) |
| rr-stoa-naming-1 | 2026-11-25 | Operator: `docs/naming.md` gains no line for `stoa`; it gives the product name's spellings and the generation codenames, and no Greek component name. [§](#rr-stoa-naming-1--docsnamingmd-gains-no-line-for-stoa) |
| rr-stoa-pin-trailers-1 | 2026-11-25 | Operator: a test pin whose only change is a registered string their fleet-channel ruling moved is re-verified in the operator-ruling form, citing that ruling's date. [§](#rr-stoa-pin-trailers-1--the-re-verification-form-for-a-pin-whose-only-change-is-a-moved-registered-string) |
| rr-stoa-plan3-1 | 2026-11-25 | Partly superseded by rr-stoa-sweep-1. Arbiter: the stoa build proceeds on its plan v3, provisionally until the review round: the shared outbound-call error type is renamed for the mesh as a whole and the rename of ssh-agent names stops at the mesh tenant's; a test pins the rule for a retired audit kind (its wording settled afterwards, rr-stoa-audit-wording-1); a test pins the outbound call's connection close; a seat also refuses the old ssh-agent name at negotiation; the prose sweep is a record text of this change, with a script-written hit list. |
| rr-stoa-sweep-1 | 2026-11-26 | Spent. Arbiter: the stoa prose sweep is recorded in the shape of the earlier sweep record, under the run transcripts, which replaces the place rr-stoa-plan3-1 gave the record; open tracked items that cite a renamed path are rewritten to the new name, each cited range re-checked to point at the same code. |
| rr-stoa-sweep-2 | 2026-11-26 | Spent. Arbiter: accepted the correction of the sweep record's classes, each class that credits the stoa change assigned from the change's diff and not from a keyword in the line, with the record regenerated and one more fast gate run at the corrected tree. |
| rr-stoa-t13v-regen-1 | 2026-11-26 | Spent. Arbiter: the prose-sweep record is regenerated in the docs commit that fixes the fragment's rows, its line numbers those of that commit's tree; its header says the earlier copy had three fragment cites off by one and line numbers from before the merge of main. |

### rr-arb203-answered-1 — the audit log's write step is to refuse a retired kind, in a follow-up change

- **Date:** 2026-11-27
- **Decided by:** operator, on the arbiter's recommendation
- **Status:** in force
- **Question:** The local review round over this change's fixes found that the retired-kind guard's type check still skips the audit crate's own file. Is the guard patched again in this change, or does the audit log's write step refuse a retired kind in a follow-up change?
- **Decision:** The retired-kind guard's remaining gap is not patched in this change. The audit log's write step is to refuse a retired kind, in a follow-up change with its own review. That work is filed as owed t13/105, kind hardening, not a release gate.
- **Why:** The operator gave no reason of their own.
- **Supersedes:** none

### rr-stoa-guard-gap-2 — under `crates/`, outside the audit crate's `lib.rs`, a retired payload type is named only on its decode line

- **Date:** 2026-11-26
- **Decided by:** arbiter
- **Status:** in force
- **Question:** The plan for the guard follow-up (rr-stoa-guard-gap-1) refuses every line under `crates/`, outside the audit crate's `lib.rs`, that names a retired payload type, except the line that decodes it. A decoder then cannot bring the type in through an import. Does the follow-up proceed on that plan?
- **Decision:** It proceeds. Under `crates/`, outside the audit crate's `lib.rs`, a retired payload type is named only on the line that decodes it, never through an import.
- **Why:** Stricter is the point of the follow-up, and at that head nothing under `crates/` imported either retired type, so the rule cost no existing code.
- **Supersedes:** none

### rr-stoa-guard-gap-1 — the retired-kind guard refuses a line under `crates/` that names a retired type

- **Date:** 2026-11-26
- **Decided by:** arbiter
- **Status:** in force
- **Question:** The test that the retired-kind rule names as its check refused a retired payload type only where the name stood beside a struct brace or a `::default(` call, so a payload built through a type alias, or a variable annotated with the retired type and filled by `Default::default()`, passed it. Is that gap noted for later or closed in this change?
- **Decision:** Closed in this change by one follow-up commit: test code, and this ledger's two rows for it. The test refuses any line of a `.rs` file under `crates/`, outside the audit crate's `lib.rs` and any directory named `target`, that names a retired payload type, unless the line decodes it; its check that each replacement kind is built, and its floor on files scanned, stay. The test reads `crates/` only; source outside it is not covered. The normative sentences are not touched. The ruling required two new splices with frozen predictions, one per gap, and a re-run of the earlier struct-literal splice, to show the test discriminates.
- **Why:** The approved normative sentence names this test as its check, so a known limit of the test was the operator's to know at once; closing it cost no existing code, since at that head nothing under `crates/` outside the audit crate's `lib.rs` named either retired type.
- **Supersedes:** none

### rr-stoa-agent1-retired-1 — `proxenos/agent/1` is retired after the rename

- **Date:** 2026-11-25
- **Decided by:** operator
- **Status:** in force
- **Question:** The ssh-agent forwarding channel moves from `proxenos/agent/1` to `proxenos/ssh-agent/1`, and the registry is append-only. Is the old string retired (never bound again) or left unbound for later reuse, as `proxenos/a2a/1` is?
- **Decision:** Retired: never bound again. A seat on an older build can then never reach a different protocol under that name. The wording of the registry entry was approved by name afterwards (rr-stoa-batch2-1).
- **Why:** The operator took the recommended option and gave no reason of their own.
- **Supersedes:** none

### rr-stoa-audit-wording-1 — the audit-kind texts of the stoa move

- **Date:** 2026-11-25
- **Decided by:** operator
- **Status:** in force
- **Question:** The stoa move adds two fleet-operation audit kinds and stops writing the two they replace. The wording of the invariants and the agent guide on the registered count and the replaced kinds went to the operator by name: approve it with the clause that a retired kind's name is never reused, approve it without that clause, or hold.
- **Decision:** The registered count rises to 63 with the two new kinds. The two replaced kinds are retired: still registered and counted, so the rows that carry them decode, and written by no code path; a retired kind's name is never reused. The wording approved, with that clause, is the arbiter's edited form, which says no code path writes a retired kind rather than that it is never written again.
- **Why:** The operator took the recommended form and gave no reason of their own. The arbiter's reason for its edit: a seat on an older build writes the replaced kinds until its cutover, so the edited form stays true before the cutover sitting.
- **Supersedes:** none

### rr-stoa-cutover-window-1 — the cutover sitting's date is picked at the merge clear

- **Date:** 2026-11-25
- **Decided by:** operator
- **Status:** in force
- **Question:** The stoa change ends in a cutover sitting the operator runs on every seat. When: which dates, given that the standing grants lapse on 2026-12-20 and a grant re-issue sitting is owed before then?
- **Decision:** The date is picked once the change has its merge clear, because the merge date is not known yet. The sitting is not held on the day of the grant re-issue sitting, and it is done before 2026-12-20.
- **Why:** The operator took the recommended option and gave no reason of their own.
- **Supersedes:** none

### rr-stoa-naming-1 — `docs/naming.md` gains no line for `stoa`

- **Date:** 2026-11-25
- **Decided by:** operator
- **Status:** in force
- **Question:** Does `docs/naming.md` gain a line about the Greek component names (`agora`, `stoa`): one line, or none?
- **Decision:** No line. The file gives the product name's spellings, the daemon binary's and the `proxenos-*` components' among them, and the generation codenames; it names no Greek component. The option shown to the operator said the file names no component, which is not exact.
- **Why:** The operator took the recommended option and gave no reason of their own.
- **Supersedes:** none

### rr-stoa-pin-trailers-1 — the re-verification form for a pin whose only change is a moved registered string

- **Date:** 2026-11-25
- **Decided by:** operator
- **Status:** in force
- **Question:** May a test pin whose only change is a registered string that the fleet-channel ruling (rr-fleet-plan2-2, 2026-11-19) moved carry the operator-ruling Re-verified trailer citing that ruling's date? The options were to accept that for this class, or to review each pin list by name.
- **Decision:** Accepted for this class: a pin whose only change is a registered string that ruling moved (`proxenos/a2a/1` to `proxenos/stoa/1`, or `proxenos/agent/1` to `proxenos/ssh-agent/1`) is re-verified in the operator-ruling form, citing that ruling's date. A pin with any other change to an assertion, an expected value or a table row is outside this class. The earlier commit that already carried such a trailer stands as built. For the next commit the operator was shown, for information before its go, the classified pin list of an earlier build of it that did not land, and the counts for the rebuilt commit that landed.
- **Why:** The operator gave no reason of their own. The arbiter put the question because it had applied the fleet-channel ruling to pins that ruling had not been asked about.
- **Supersedes:** none
