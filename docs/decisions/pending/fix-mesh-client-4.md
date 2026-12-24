| Id | Date | Decision |
|---|---|---|
| rr-ssh-port-owner-6 | 2026-12-23 | Operator: the bound on the SSH agent's refusal rows in the invariants counts 46 reasons, so 55.2 rows/s. [§](#rr-ssh-port-owner-6--the-refusal-bound-counts-the-new-reason) |
| rr-ssh-port-owner-5 | 2026-12-23 | Operator: on Windows a proxd that runs without a signed-in user refuses every mesh SSH connection, and warns of it at its start. [§](#rr-ssh-port-owner-5--a-proxd-without-a-signed-in-user-refuses-mesh-ssh) |
| rr-ssh-port-owner-4 | 2026-12-23 | Operator: the open gap on macOS and at high ports is accepted for now and named on the security posture page. [§](#rr-ssh-port-owner-4--the-gap-that-stays-on-macos-and-at-high-ports) |
| rr-ssh-port-owner-3 | 2026-12-23 | Operator: the texts of the Windows SSH port check in the invariants, and the SSH agent's relay gate accepts 37 reasons. [§](#rr-ssh-port-owner-3--the-texts-of-the-check-and-the-agents-relay-gate) |
| rr-ssh-port-owner-2 | 2026-12-23 | Operator: a seat that cannot confirm who holds the SSH port refuses with the permanent reason `target_service_unverified` and an approved sentence. [§](#rr-ssh-port-owner-2--the-refusal-when-the-ssh-ports-holder-is-not-confirmed) |
| rr-ssh-port-owner-1 | 2026-12-23 | Operator: on Windows the SSH bridge trusts only the service named `sshd` to hold its port; macOS and high ports are an item of their own. [§](#rr-ssh-port-owner-1--who-may-hold-the-ssh-bridges-port-on-windows) |

### rr-ssh-port-owner-6 — the refusal bound counts the new reason

- **Date:** 2026-12-23
- **Decided by:** operator
- **Status:** in force
- **Question:** The reason of rr-ssh-port-owner-2 is the 46th registered one. One passage of the invariants computes the bound on the SSH agent's refusal rows from all registered reasons and still said 45 and 54.0 rows/s; the texts of rr-ssh-port-owner-3 had missed it. Does it change?
- **Decision:** Yes, in the approved words: 46 reasons, 55.2 rows/s across nine members, and the new reason is named as one that the agent's door never writes.
- **Why:** The operator gave no reason. What was shown: both numbers follow from the new reason; no limit and no behaviour changes.
- **Supersedes:** none

### rr-ssh-port-owner-5 — a proxd without a signed-in user refuses mesh SSH

- **Date:** 2026-12-23
- **Decided by:** operator
- **Status:** in force
- **Question:** Windows tells the state of the `sshd` service only to administrators, services and accounts with an interactive logon. So a proxd that runs without a signed-in user, such as a background task, cannot make the check of rr-ssh-port-owner-1 and refuses every SSH connection from the mesh. Today such a seat serves them. Is that accepted?
- **Decision:** Yes. The check stays as it is. proxd logs a warning at its start, and the changelog names the limit; the words of both were approved.
- **Why:** The operator gave no reason. What was shown: letting such a seat connect unchecked would leave the gap open there; no other question to Windows is known that an ordinary account may ask and an attacker cannot fake; and the task that Proxenos installs runs at logon, in a signed-in session. The access rights were read on one machine.
- **Supersedes:** none

### rr-ssh-port-owner-4 — the gap that stays on macOS and at high ports

- **Date:** 2026-12-23
- **Decided by:** operator
- **Status:** in force
- **Question:** On macOS, and on Linux with an SSH target port of 1024 or more, a target seat still does not ask who holds its SSH port (future/0331). Is that accepted for now, and with which words does the security posture page name it?
- **Decision:** Accepted for now. The page's row for future/0331 was approved word for word, and the row for future/0284 leaves the page in the same commit.
- **Why:** The operator gave no reason. What was shown: the gap is there today; the dialer's ssh client checks the pinned host key and stops before the login; and waiting for a check on macOS and at high ports would hold up the Windows fix.
- **Supersedes:** none

### rr-ssh-port-owner-3 — the texts of the check, and the agent's relay gate

- **Date:** 2026-12-23
- **Decided by:** operator
- **Status:** in force
- **Question:** How do the normative texts state the check of rr-ssh-port-owner-1 and its reason? And does the SSH agent's relay gate, which repeats another seat's refusal reason only if it is on a fixed list, accept the new reason too?
- **Decision:** The texts were approved word for word: in the invariants the rule itself, the second exception to "audit enforces nothing", and the counts of reasons; the comment beside the `grant.denied` record; one headline in the mesh rules file. The gate accepts the new reason, so 37 instead of 36.
- **Why:** The operator gave no reason. What was shown for 37: every grant refusal is on that list; no honest seat sends this reason there, and a dishonest one could only make a log line say it. Keeping 36 needs a second list of excluded reasons for one word.
- **Supersedes:** none

### rr-ssh-port-owner-2 — the refusal when the SSH port's holder is not confirmed

- **Date:** 2026-12-23
- **Decided by:** operator (that there is a reason, its name and its sentence); arbiter (a peer honestly sends it, so it is not one of the local-only reasons)
- **Status:** in force
- **Question:** When the check of rr-ssh-port-owner-1 fails, does the refusal get a permanent reason of its own in the audit chain, and what does the person who dials read?
- **Decision:** Yes. `target_service_unverified` joins the append-only set of denial reasons. The person who dials reads it with one sentence, whose words were approved: the seat could not confirm that the SSH server holds the port, so it did not connect them.
- **Why:** The operator gave no reason. What was shown for a reason of its own: the person who dials sees why. For the name: it is true in all three cases (the service is not running; another program holds or shares the port; the check cannot be read), and each narrower name would be wrong in at least one; it also fits the later work on macOS and high ports; and "service" is the word these rows already use, while "daemon" means proxd here.
- **Supersedes:** none

### rr-ssh-port-owner-1 — who may hold the SSH bridge's port on Windows

- **Date:** 2026-12-23
- **Decided by:** operator
- **Status:** in force
- **Question:** proxd connects an admitted SSH stream to a port on the seat's own loopback address and does not ask who listens there. On Windows another local account can take that port and receive the connection (future/0284). Whom does proxd trust to hold it, and does the same change cover macOS and ports of 1024 and up?
- **Decision:** Only the process of the running Windows service named `sshd`, under whatever account that service runs. A seat that runs a different SSH server is refused, with a reason, and no setting names another service. macOS and high ports are not part of this change; they get an item of their own.
- **Why:** The operator gave no reason. What was shown for the first part: the check stops another local account from receiving the connection, a different SSH server is refused with the reason, and the facts were measured on one Windows build with OpenSSH 9.5p2 only. The risk was shown too: if a later version hands connections to another process, those seats refuse all SSH until proxd is updated. No reason was shown for the second part.
- **Supersedes:** none
