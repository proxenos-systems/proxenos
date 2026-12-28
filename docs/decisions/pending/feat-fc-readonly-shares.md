| Id | Date | Decision |
|---|---|---|
| rr-operator-readonly-shares-1 | 2026-12-27 | Operator: proxd serves a read-only folder to a Linux micro-VM and refuses every change on its own side; for that our copy of the `p9` crate gets a third opt-in switch. Read-only holds for the share, not for the folder, and the documentation and the rule say so. One cited test changes its name and its meaning. [§](#rr-operator-readonly-shares-1--read-only-folders-on-the-linux-micro-vm) |

### rr-operator-readonly-shares-1 — read-only folders on the Linux micro-VM

- **Date:** 2026-12-27
- **Decided by:** operator
- **Status:** in force
- **Question:** A Linux micro-VM refuses a read-only folder at create. Shall our copy of the `p9` crate get a read-only switch, off by default, so that proxd itself refuses every change? What holds when the same files are also shared through a second, writable folder: say it in the documentation and in the rule, also warn at create, or refuse such a sandbox? And may the test `create_ro_bind_refused_writable_bind_accepted`, which a closed record cites, become `create_serves_a_bind_in_either_mode`?
- **Decision:** Yes to the switch. Read-only holds for the share, not for the folder; the documentation and the rule say so, with no warning and no refusal at create. Yes to the test's new name and meaning, with a dated note at the record.
- **Why:** What was shown: Landlock has no right for a change of mode, owner or times, so there the server's own check stands alone; the guest's read-only mount is no protection, since a guest that has been broken into can undo it; and refusing the overlap would take away a use that is possible on the other systems today.
- **Supersedes:** none
