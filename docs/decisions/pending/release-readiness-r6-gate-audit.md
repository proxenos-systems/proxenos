| Id | Date | Decision |
|---|---|---|
| rr-r6-delta-1 | 2026-11-15 | Spent. Arbiter: the fixes for #854's delta review; owed t1/06 stays Fixed with its refusal branches stated as unproven in the tree, and owed t1/04's fate went to the operator (rr-r6-t1-04-1); the t1/01 entries corrected to match their source, with no supersede. |
| rr-r6-t1-04-1 | 2026-11-15 | Spent. Operator: chose to have owed t1/04's guarded line run on saga, its target seat, instead of accepting the residual; run read-only, it printed the pass value, and t1/04 stays Fixed. |
| rr-r6-r1-1 | 2026-11-15 | Spent. Arbiter: the fixes for #854's first review round accepted as worded, plus a clause recording any first real use of t1/01's path before the re-issue and a fact on whether W2's saga step ran; the two unfiled owed citations closed by a merge precondition, not text. |
| rr-r6-t1-01-2 | 2026-11-15 | Operator: asked again about owed t1/01 with a corrected description of how a fault shows on the asking machine; the pick stands. [§](#rr-r6-t1-01-2--owed-t101s-fate-asked-again) |
| rr-r6-t1-05-1 | 2026-11-15 | Arbiter: owed t1/05 is Fixed by #820 with its deferral named, and the deferred refusal becomes a new owed item. [§](#rr-r6-t1-05-1--owed-t105s-fate-and-its-deferred-refusal) |
| rr-r6-t1-01-1 | 2026-11-15 | Operator: owed t1/01 is Accepted, and a live signature check joins the standing-grant re-mint. [§](#rr-r6-t1-01-1--owed-t101s-fate) |

### rr-r6-t1-01-2 — owed t1/01's fate, asked again

- **Date:** 2026-11-15
- **Decided by:** operator
- **Status:** in force
- **Question:** rr-r6-t1-01-1 was decided on an option that described a fault in record (a)'s rebinding as a refused signature at first use. On the asking machine (mac-dev, under enforcement `on`), such a fault may show only as a failed git or GitHub operation, possibly inside a sandbox with no cause named. With that corrected description, does the fate stand?
- **Decision:** The pick stands: owed t1/01 stays Accepted, and the live check stays at the record's re-issue before 2026-12-20.
- **Why:** The fault still fails closed (no signature is served), and the exposure ends on the record's lapse date. The operator took the recommended option.
- **Supersedes:** none

### rr-r6-t1-05-1 — owed t1/05's fate, and its deferred refusal

- **Date:** 2026-11-15
- **Decided by:** arbiter
- **Status:** in force
- **Question:** Owed release-readiness t1/05 (the re-root runbook's certs-only fallback could carry revoked uuids) needs a fate before Gate BETA's cut. #820 shipped the ruled §14 STOP line, but rr-beta2-sync-13 deferred the code half: `compose-request` refusing an `--existing` uuid that the installed snapshot lists as revoked. Once the t1 dir closes, nothing would track that deferral.
- **Decision:** t1/05 is Fixed by #820, and its close text names the deferral. The deferred refusal is filed as a new owed item, not a future, with rr-beta2-sync-13's trigger as its Blocking line: the first phone-driven revocation ceremony. It is `owed/release-readiness/t9/35`, numbered by the coordinator, and its fate is triaged at the release-readiness close.
- **Why:** Without its own item, the deferral is lost silently when the dir closes, and only the manual STOP line would guard the first revocation ceremony. A deferral found during a phase is an owed item.
- **Supersedes:** none

### rr-r6-t1-01-1 — owed t1/01's fate

- **Date:** 2026-11-15
- **Decided by:** operator
- **Status:** in force
- **Question:** Owed release-readiness t1/01 needs a fate before Gate BETA's cut. After W3 (the house mesh's re-root of 2026-11-13), record (a), the Windows seat mjolnir's SSH-signing grant record, was verified offline under the new uuids, and no live served signature under it is recorded. The record runs to 2026-12-20 and is mjolnir's only signing path.
- **Decision:** Accepted, with the residual stated: the record is verified offline only. One served signature is folded into the standing-grant re-mint ceremony owed before 2026-12-20.
- **Why:** The operator took the arbiter's recommendation. Its case was that a rebinding fault shows as a refused signature at first use, not silently, and that the re-mint is already a ceremony that can carry the live check.
- **Supersedes:** none
