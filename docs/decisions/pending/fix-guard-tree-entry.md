| Id | Date | Decision |
|---|---|---|
| rr-invariants-4580-1 | 2026-11-20 | Operator: invariants.md says the ceremony and signing paths are proven byte-unchanged from each path's entry (mode and blob) in the commit, the index and the work tree, where it said by diff; the rest of the bullet is unchanged. Supersedes rr-t9-23-13 in part. [§](#rr-invariants-4580-1--the-signing-paths-are-proven-from-their-tree-entries) |
| rr-868-delta4-triage-1 | 2026-11-20 | Operator, on the arbiter's triage: #868's fourth review is answered by a comment-only commit to the guard and its harness, and the three limits that need code (P11's anchor, the exact symlink-target read, the directory base's state-dependent naming) are filed as owed t9/82; t9/56's Fixed line stands. [§](#rr-868-delta4-triage-1--868s-fourth-review-the-comments-are-corrected-and-three-limits-are-owed) |
| rr-868-round3-fix-1 | 2026-11-20 | Operator, on the arbiter's terms: #868's third review is answered in the PR. On a signing path that is not a regular file at the base, the guard also names a state whose entry changed, and the verdict stays a failure; three must-fail cases pin it, the harness drops a count and sets its fixture's core.fileMode, and one refactor finding is declined. [§](#rr-868-round3-fix-1--868s-third-review-a-changed-non-regular-base-entry-is-named) |
| rr-arb12-answer-1 | 2026-11-19 | Operator: #868's delta review is answered by letting a listed, approved repair of a signing path that is not a regular file at the base pass (an unapproved repair is still refused), and by reading the work tree's executable bit under the checkout's core.fileMode, as git records it. [§](#rr-arb12-answer-1--868s-delta-review-an-approved-repair-passes-and-the-bit-follows-corefilemode) |
| rr-868-r1-triage-1 | 2026-11-18 | Arbiter, with the operator's approval of the guard's behaviour: #868's first review is answered by refusing a signing path reached through a symlinked leading directory in the work tree and reading the work tree's executable bit from the owner's bit; a signing path that is not a regular file at the base, already refused, is now refused by name, once; the bytes-only wording is corrected in the guard's comments and the phone README while the PASS lines keep "byte-unchanged"; two findings are declined, and t9/56's Blocking line is restored. [§](#rr-868-r1-triage-1--868s-first-review-two-guard-refusals-the-base-named-and-two-declines) |
| rr-guard-tree-entry-suite-1 | 2026-11-18 | Operator: the fail-first proof of rr-guard-tree-entry-1's harness cases goes through panoptest, as one table suite that runs the guard's harness (`bounded-egress-table`), cited by run id: VIOLATED against the old guard, MET against the new one. [§](#rr-guard-tree-entry-suite-1--the-guards-fail-first-proof-goes-through-a-panoptest-table-suite) |
| rr-guard-tree-entry-1 | 2026-11-17 | Operator: the bounded-egress guard (`ios/tools/assert-bounded-egress.sh`) judges each guarded signing path by its tree entry, mode and blob, so a symlink or a mode change is refused by name; its harness gains a case for each, proved to fail first (owed t9/56). [§](#rr-guard-tree-entry-1--the-signing-file-guard-judges-each-path-by-its-tree-entry) |

### rr-guard-tree-entry-1 — the signing-file guard judges each path by its tree entry

- **Date:** 2026-11-17
- **Decided by:** operator
- **Status:** in force
- **Question:** Check 3 of the bounded-egress guard passed a change to a guarded signing file when the file's
  bytes, read through the filesystem, matched an approved transition. A guarded path committed as a symlink to
  a copy of approved bytes, or an approved change carrying a mode change, therefore passed. How should the
  guard judge a guarded path?
- **Decision:** by its tree entry, mode and blob, not by its bytes read through a link: a symlink or a mode
  change on a guarded path is refused, and the refusal names the path and what changed. The harness gains a
  case for each, each shown to fail on the old guard before it passes on the new one.
- **Why:** the gap owed t9/56 records: the signing-file approval rule rests on this check, and git records a
  symlink or a mode at the path, not the bytes the link points at.
- **Supersedes:** none

### rr-guard-tree-entry-suite-1 — the guard's fail-first proof goes through a panoptest table suite

- **Date:** 2026-11-18
- **Decided by:** operator
- **Status:** in force
- **Question:** rr-guard-tree-entry-1 requires each new harness case to be proved to fail first. No panoptest
  suite ran the guard's harness. Should that proof be plain harness runs with their output kept, or panoptest
  runs?
- **Decision:** panoptest: one table-suite entry in `panoptest.toml` runs the harness, with no new script and no
  CI change. The run against the old guard is predicted VIOLATED with the new cases missed, the run against the
  new guard MET, and each is cited by run id.
- **Why:** the arbiter recommended a table suite, and the repository's rule is that a discrimination proof is a
  panoptest run cited by run id. The operator gave no further reason.
- **Supersedes:** none

### rr-868-r1-triage-1 — #868's first review: two guard refusals, the base named, and two declines

- **Date:** 2026-11-18
- **Decided by:** arbiter; the operator approved the three changes to the guard's behaviour
- **Status:** in force
- **Question:** #868's first review found eight things in the tree-entry guard and its close. Which are fixed
  in this PR, which are declined, and which change what the guard refuses?
- **Decision:**
  - Fixed, changing what the guard refuses, with the operator's approval: a signing path reached through a
    symlinked leading directory in the work tree is refused, naming that directory; and the work tree's
    executable bit is read from the owner's bit, not by asking whether this user may execute the file.
  - Fixed without a change in what is refused: a signing path that is not a regular file at the base, which
    the old guard already refused through the work tree, is refused by name, once, with the three states in
    agreement; two PASS conditions that could never decide anything are removed; the
    approved-transition comment and the phone README name the mode as well as the blob. The PASS lines keep
    "byte-unchanged", and the normative headlines are unchanged.
  - Restored: t9/56's `Blocking: Gate RELEASE` line, which the close had dropped.
  - Declined: caching the approval match across the three states, which costs milliseconds, and an
    `Introduced-in` trailer, because t9/56's defect came in on the integration branch and never reached main.
  - A stated limit: on a mount that marks every file executable, a hand run refuses every signing file; it
    fails closed, and CI's checkouts are unaffected.
- **Why:** the symlinked-directory finding contradicted the cleared claim that the work tree is never read through a link,
  and the others are a latent inconsistency, a mismatch with git's own rule, and record and wording fixes.
- **Supersedes:** none

### rr-arb12-answer-1 — #868's delta review: an approved repair passes, and the bit follows core.fileMode

- **Date:** 2026-11-19
- **Decided by:** operator; one must-fail harness case added by the arbiter
- **Status:** in force
- **Question:** #868's delta review found that the first review's base refusal also refused every repair of
  that base, approved or not, and that the work tree's executable bit was read where git would ignore it
  (core.fileMode false). Should the guard change either?
- **Decision:**
  - A signing path that is not a regular file at the base is refused by name only while some state still holds
    that entry. A state holding a regular file is judged against 100644, so a repair passes only as a listed,
    approved transition from the base's blob, held by its commit. An unapproved repair is still refused, as not
    an approved transition.
  - When core.fileMode is false, the work tree's regular file takes the mode git would record: the index
    entry's regular mode, else 100644. Otherwise it takes the owner's bit, as before.
  - The harness gains a must-pass case for each (an approved repair; core.fileMode false with a work-tree-only
    executable bit) and a must-fail case, an unapproved repair (the arbiter's addition), each shown to miss on
    the previous guard.
- **Why:** the delta review: the guard refused its own fix, and it refused a bit that can never reach a commit,
  since `git add` keeps the index's mode when core.fileMode is false.
- **Supersedes:** none; it narrows rr-868-r1-triage-1's base refusal.

### rr-868-round3-fix-1 — #868's third review: a changed non-regular base entry is named

- **Date:** 2026-11-20
- **Decided by:** operator; the arbiter set the fix's terms
- **Status:** in force
- **Question:** #868's third review found that a signing path that is not a regular file at the base, changed on a
  branch, was refused only as an unrepaired base, so the change went unnamed; it also found two harness fragilities,
  a record range one short, and a copy-pasted conditional. How is the review answered?
- **Decision:**
  - The review is answered in the PR.
  - On a signing path that is not a regular file at the base, the guard also names a state whose entry changed. The
    verdict was already a failure and stays one.
  - Three must-fail harness cases pin the naming.
  - The harness's P11 line drops its count, and its fixture sets core.fileMode.
  - One refactor finding is declined.
  - One further delta review follows.
- **Why:** the third review: a refusal that names the change tells a reviewer what the guard saw.
- **Supersedes:** none

### rr-868-delta4-triage-1 — #868's fourth review: the comments are corrected and three limits are owed

- **Date:** 2026-11-20
- **Decided by:** operator; the arbiter triaged
- **Status:** in force
- **Question:** #868's fourth review found that P11's must line has no anchor, that the guard's comment stated only
  one way a symlink target's trailing newlines read, that the harness header said M78's link target exists in the
  fixture, and that the guard's comment did not say where a moved gitlink is named; it also asked that t9/56's Fixed
  line name the comment-only commit 6b3f1d4f. How is it answered?
- **Decision:**
  - A comment-only commit corrects the guard's two comments and the harness header.
  - The three limits a fix would need code for (P11's anchor, the exact read of a symlink target, the
    state-dependent naming for a directory base) are filed as owed t9/82.
  - t9/56's Fixed line stands: its commit list names the commits that change executable lines.
- **Why:** the arbiter's triage: none of the three limits changes a verdict of the guard, and each code fix would
  need its own proof run; the comments could be corrected at once.
- **Supersedes:** none

### rr-invariants-4580-1 — the signing paths are proven from their tree entries

- **Date:** 2026-11-20
- **Decided by:** operator
- **Status:** in force
- **Question:** #868's third review found that invariants.md says the ceremony and signing paths are proven
  byte-unchanged "by diff", while the guard now judges each path by its entry in three states. Should the
  normative line say what the guard reads?
- **Decision:** invariants.md says the paths are proven from each path's entry (mode and blob) in the commit, the
  index and the work tree, rather than asserted. The rest of the bullet is unchanged.
- **Why:** the line names how the property is proven, and since #868 the guard reads tree entries, not a diff.
- **Supersedes:** rr-t9-23-13 (in part: the words "proven by diff" only)
