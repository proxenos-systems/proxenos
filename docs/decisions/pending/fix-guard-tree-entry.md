| Id | Date | Decision |
|---|---|---|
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
