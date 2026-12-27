| Id | Date | Decision |
|---|---|---|
| rr-operator-t6-08-close-1 | 2026-12-27 | Operator: owed t6/08 closes as Fixed, with its limits named. [§](#rr-operator-t6-08-close-1--owed-t608-closes-with-its-limits-named) |

### rr-operator-t6-08-close-1 — owed t6/08 closes with its limits named

- **Date:** 2026-12-27
- **Decided by:** operator
- **Status:** in force
- **Question:** On Windows a sandbox can be stopped again after Windows' own VM service has restarted (#1117). No run has shown a crash of that service, several VMs at once, the installed helper, or on Windows the 3 seconds before the second list, which are chosen, not measured. A helper that restarted after the service did leaves our VM running, with an error that names the command to end it. A helper that has restarted, or was installed again, believes one list: if that list lacked a running VM for a moment, the sandbox would be reported stopped while it runs. May the item, which had to be done before 1.0, close as Fixed?
- **Decision:** Yes, with these limits named.
- **Why:** The operator gave no reason. The reasons shown: the operator chose this fix by name, it is on main, a VM on a real Windows machine was stopped after a restart of the service, in a run from before the second list was added, and each of 14 parts of the rule, taken out, made its test fail.
- **Supersedes:** none
