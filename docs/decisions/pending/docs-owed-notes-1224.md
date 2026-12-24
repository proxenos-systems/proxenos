| Id | Date | Decision |
|---|---|---|
| rr-operator-posture0147-1 | 2026-12-24 | Operator: the security posture page's row for future/0147 also names an impostor that holds the SSH port of a macOS or Linux seat. [§](#rr-operator-posture0147-1--the-row-for-future0147-names-the-port-of-a-macos-or-linux-seat) |
| rr-operator-fc-gaps-1 | 2026-12-24 | Operator: owed t11/16 and t11/17, two gaps of the micro-VM tier on Linux, do not block 1.0, and the security posture page gets a row for each. [§](#rr-operator-fc-gaps-1--two-gaps-of-the-micro-vm-tier-on-linux-do-not-block-10) |

### rr-operator-posture0147-1 — the row for future/0147 names the port of a macOS or Linux seat

- **Date:** 2026-12-24
- **Decided by:** operator
- **Status:** in force
- **Question:** The security posture page's row for `future/0147` named only a host that is not a seat of the mesh. A harness that loosens its own
  host-key check can also reach an impostor that holds the SSH port of a macOS or Linux seat (`future/0331`); a Windows seat checks who holds the
  port. May the row say so, in the words shown?
- **Decision:** Yes, in those words. The row's reason stays.
- **Why:** The operator gave no reason.
- **Supersedes:** rr-posture-rows-17 (in part: the words of the "What" cell of `future/0147`'s row)

### rr-operator-fc-gaps-1 — two gaps of the micro-VM tier on Linux do not block 1.0

- **Date:** 2026-12-24
- **Decided by:** operator
- **Status:** in force
- **Question:** Two gaps of the micro-VM tier on Linux were read in the code: after a restart without the tier, old sandboxes stay listed as
  active and a destroy reports success without looking (`owed/release-readiness/t11/16`); a create has no deadline and writes its row only
  after the VM has started (`owed/release-readiness/t11/17`). Do they block 1.0, and may the security posture page carry a row for each, in
  the words shown?
- **Decision:** Neither blocks 1.0. Both are fixed with the next change to the same startup and create code. The page gets both rows as
  shown. The row of `owed/release-readiness/t11/16` was corrected before the commit, with the operator's approval: it now also says that a
  program in a sandbox can help to cause the stuck VM.
- **Why:** The reasons shown to the operator: both are of low severity, and no way is known for a sandbox to cause the second gap. In the
  first, a VM runs on only when two things come together: it was already stuck, which a program in the sandbox can help to cause, and a
  startup check fails at the restart, which nothing inside a sandbox can cause.
- **Supersedes:** none
