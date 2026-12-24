| Id | Date | Decision |
|---|---|---|
| rr-words-2688 | 2026-12-23 | Spent. Operator: `invariants.md` and the micro-VM rules say that `proxd` asks the user's systemd for the VMM's scope, which failures let the VM run on without one, and that a `proxd` that runs as root places none. |
| rr-container-removal-6 | 2026-12-23 | Arbiter: `proxd` asks the user's systemd itself for a micro-VM's scope, and a create fails when the VMM is not in its scope under its limits. [§](#rr-container-removal-6--proxd-asks-systemd-itself-for-a-micro-vms-scope) |

### rr-container-removal-6 — proxd asks systemd itself for a micro-VM's scope

- **Date:** 2026-12-23
- **Decided by:** arbiter
- **Status:** in force
- **Question:** libcgroups placed the VMM in its scope, and it never closes its bus connections (`owed/release-readiness/t7/29`). `proxd` can make the two requests to systemd itself, over the `dbus` crate that `keyring` already brings. Which failures refuse the create, how is the crate pinned, and what happens when `proxd` runs as root?
- **Decision:** The VM runs on without a scope, with a warning, as before, when the request to systemd cannot be made: no unified cgroup v2 on the host, no session bus or one that does not let `proxd` in, no systemd on it, or no placement lock. Every failure after the request refuses the create, a timeout included, and so does a scope that does not have the VMM under its memory limit within 5 s, or that may swap where the host accounts swap per cgroup. `dbus` gets no exact pin. A `proxd` that runs as root places no VMM and warns.
- **Why:** systemd leaves a limit out without an error when the controller is missing, and libcgroups refused when it could not set one. The lock file already holds the crate's version, a test holds that no connection stays open, and an exact pin would slow a security update. Root is unsupported in this release.
- **Supersedes:** none
