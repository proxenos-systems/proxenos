| Id | Date | Decision |
|---|---|---|
| rr-container-tier-removed-1 | 2026-12-27 | Operator: the Linux container tier is removed; every sandbox on Linux is a Firecracker micro-VM. [§](#rr-container-tier-removed-1--the-linux-container-tier-is-removed) |

### rr-container-tier-removed-1 — the Linux container tier is removed

- **Date:** 2026-12-27
- **Decided by:** operator
- **Status:** in force
- **Question:** On Linux a sandbox could also be a container on the host's own kernel, off unless switched on. Does that tier stay?
- **Decision:** The Linux container tier is removed. Every sandbox on Linux is a Firecracker micro-VM. A request for a container is a request for a kind that does not exist. There is no upgrade path. Stored data still decodes, and retired numbers are never reused.
- **Why:** [ADR 0039](../0039-every-sandbox-is-a-virtual-machine.md) has the reasons: a container shares the host's kernel, the second tier was a second copy of most sandbox rules and tests, and nothing has been released yet.
- **Supersedes:** rr-t7f-5; rr-virtualized-box-1; rr-1041-review-1; rr-container-tier-linux-only-1; rr-container-tier-texts-1; rr-container-tier-texts-2 (in part: all but the dated notes in closed documents); rr-container-tier-1 (in part: that the tier stays, with its faults left); rr-linux-sandbox-plan-2 (in part: its container half); rr-t7-03-plan-1 (in part: the refusal of a single socket, pipe or device at a container create); rr-t7-29-upgrade-1 (in part: that `libcontainer` moves on before 1.0; it goes instead)
