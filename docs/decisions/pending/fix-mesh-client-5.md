| Id | Date | Decision |
|---|---|---|
| rr-keryx-4 | 2026-12-27 | Operator: the form and the words of the app's Grants pane for the other machines, for this machine's setting and for the reference table; and the user guide that goes with it. [§](#rr-keryx-4--the-grants-pane-and-its-guide) |
| rr-keryx-3 | 2026-12-27 | Partly superseded by rr-keryx-4. Operator: how seats hand each other the member list and the grant set, and the texts that say so, in the specs and for people. [§](#rr-keryx-3--the-texts-of-the-hand-over-in-the-specs-and-for-people) |
| rr-keryx-2 | 2026-12-24 | Operator: the normative texts of the grant kind `keryx`, and the comments on the audit rows of the hand-over. [§](#rr-keryx-2--the-texts-of-the-grant-kind-and-of-the-audit-rows) |
| rr-keryx-1 | 2026-12-23 | Operator: the permanent names of the way in which seats hand each other the member list and the grant set. [§](#rr-keryx-1--the-names-of-the-hand-over-between-seats) |

### rr-keryx-4 — the Grants pane and its guide

- **Date:** 2026-12-27
- **Decided by:** operator
- **Status:** in force
- **Question:** How does the Grants pane show what the other machines have and enforce, what this machine's setting blocks, and what each setting does? And with which words does the user guide follow it?
- **Decision:** Approved on pages with made-up answers, after six versions. In the table "Other machines" a cell holds one word, and what is longer stands in full under the table as notes. A column shows each machine's enforcement setting, green at on and amber at audit and off. This machine's setting stands at the top with a short text on what it blocks. The matrix of the settings is a reference table below the live one, without colours, in plainer words. The words are in the app's sources and, for the matrix, in `docs/prds/release-readiness/ux.md` (D5). The user guide was approved word for word, old beside new, under a new title, "Removing a machine or a permission from your mesh"; its file name stays. The changelog entry opens with the same words. After an outside review these were shown and approved word for word too: the guide's step 3, now two steps, so that the first machine is checked first; the row of `future/0312` in the security posture statement; the phrase on equal numbers in the invariant on installing a grant set; and the changelog entry on a revoked grant after a restart.
- **Why:** The operator wanted short warnings, rows of one height at normal window widths, and live data that cannot be mistaken for the reference table. They also wanted the guide's title to name the mesh.
- **Supersedes:** rr-keryx-3 (in part: the texts of the app's section "Other machines", the user guide and the first words of the changelog entry)

### rr-keryx-3 — the texts of the hand-over, in the specs and for people

- **Date:** 2026-12-27
- **Decided by:** operator
- **Status:** partly superseded by rr-keryx-4
- **Question:** With which behaviours do seats hand each other the member list and the grant set, and with which words do the specs, the app and the guides say so?
- **Decision:** Each text was approved word for word: the audit reason `same_seq_other_content` and its two places in the invariants; the names under which a seat shows what the other seats have, the state `none` among them; the texts of the setting, of the log warnings and of the app's section "Other machines"; the user guide "Taking access back", the runbooks and the notes in the decision records; the invariant on the hand-over, its headline in `.claude/rules/mesh.md`, the number in CLAUDE.md, the threat model, the security page and the changelog entry. Four behaviours were approved with them. A seat takes a newer set from any member, and no setting stops it, so removing the files on one seat no longer ends its grants. After a start, a seat takes no set before it has looked at its own two copies. Two different sets with one number do not stop the member list. A set is not taken without the member list that belongs to it.
- **Why:** What was shown: a removal that is put on one seat has to reach every seat that is online, and a setting that refuses sets would keep revocations out too. The prices were shown too: every member with a capability key can read the whole set, a wrong set also spreads within seconds, and a seat that is off or runs an older version keeps the old set until it gets the new one.
- **Supersedes:** none

### rr-keryx-2 — the texts of the grant kind and of the audit rows

- **Date:** 2026-12-24
- **Decided by:** operator
- **Status:** in force
- **Question:** With which words do the normative texts state the grant kind of rr-keryx-1, and the comments on the audit rows what each new field means? And if the giving seat cannot write its `serve_grant_set` row, does it still hand the grant set over?
- **Decision:** The texts were approved word for word: the two passages of the invariants, the checklist line in CLAUDE.md, the comment in `capabilities.proto`, and the comments in `audit_events.proto`, which come with the commits that write those fields. The set is handed over even if the row cannot be written; one warning names the seat and the set instead.
- **Why:** What was shown: a grant is revoked by leaving it out of the next set, so a seat that cannot write its log would otherwise keep a revoked grant alive on the others. The price was shown too: `mesh.stoa_served` then has two rules, and if the giving seat cannot write its log and the receiving seat is dishonest, no row says who got the set. The operator gave no further reason.
- **Supersedes:** none

### rr-keryx-1 — the names of the hand-over between seats

- **Date:** 2026-12-23
- **Decided by:** operator
- **Status:** in force
- **Question:** Seats are to hand each other the member list and the grant set (future/0102). What are the permanent names of the protocol, of the grant kind that opens it, of the setting and of the words in the audit log?
- **Decision:** The set of names was approved. The protocol is `proxenos/keryx/1`, after the Greek word for a herald; the grant kind is `keryx`, number 30; the setting is `[mesh] serve_signed_state`. In the audit log: the sources `peer` and `kept`, the reasons `same_seq_other_content` and `issuer_not_peer`, the operation `serve_grant_set`, and the fields `peer_device_uuid`, `grant_set_seq` and `suppressed`. Approved in the same set: the file `grant-set.kept.bin`, and the names of the fields and states in which a seat shows how it stands with each other seat.
- **Why:** The operator wanted a better name than the first proposal, seat-sync, and leaned towards a Greek one.
- **Supersedes:** none
