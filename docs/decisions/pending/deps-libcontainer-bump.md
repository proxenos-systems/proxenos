| Id | Date | Decision |
|---|---|---|
| rr-t7-03-words-1 | 2026-12-23 | Spent. Operator: `invariants.md` names 0.7.0 as the pinned version of `libcontainer` and `libcgroups`, in the pin's own rule and in the clone rule's operand order. |
| rr-t7-03-plan-1 | 2026-12-23 | Arbiter: `libcontainer` and `libcgroups` move to 0.7.0, not to 0.8.0 or later, and a create that mounts a single socket, pipe or device into a container sandbox stays refused. [§](#rr-t7-03-plan-1--libcontainer-moves-to-070-not-further) |
| rr-1041-review-1 | 2026-12-23 | Arbiter: `proxd` starts a container only when its first process is in the sandbox's own cgroup. [§](#rr-1041-review-1--a-container-starts-only-in-its-own-cgroup) |
| rr-1041-words-1 | 2026-12-23 | Spent. Operator: `invariants.md` and the checklist say that a container's bind source is a directory or a regular file, that one kill goes to a pid (an init refused at or before its start), whose child the init is, and what is known of a rootless `root.readonly` on 0.7.0. |
| rr-1041-words-2 | 2026-12-23 | Spent. Operator: `invariants.md` and the checklist say that a container starts only when its init is in the sandbox's own cgroup. |

### rr-t7-03-plan-1 — libcontainer moves to 0.7.0, not further

- **Date:** 2026-12-23
- **Decided by:** arbiter
- **Status:** in force
- **Question:** The release was to ship with a newer `libcontainer` than 0.6.0 (owed/release-readiness/t7/03). 0.7.0, 0.8.0 and 0.9.0 exist. Which one, and may the side effect stand that a single socket, pipe or device can be mounted into a container sandbox?
- **Decision:** 0.7.0, and a new owed item for 0.9.x or later. The side effect does not stand: proxd refuses such a mount at create, as a bad request, and with it every source it cannot check. Root mode stays unmeasured and is written as not run. `rootfs_ro_mount` and the swap ceiling's spelling stay as they are.
- **Why:** 0.7.0 clears RUSTSEC-2024-0437 with no change to the code that calls it. From 0.8.0 on, the systemd driver attaches a device filter to every cgroup, which would change the placement of the default Linux tier, and it needs libbpf to build. A single socket, pipe or device never mounted on 0.6.0, so refusing it takes nothing away, and a library bump is not the place to open a new kind of mount. Refusing a source that proxd cannot check costs one rare case: a folder or file below a folder of proxd's own user that has no search permission.
- **Supersedes:** none

### rr-1041-review-1 — a container starts only in its own cgroup

- **Date:** 2026-12-23
- **Decided by:** arbiter
- **Status:** in force
- **Question:** With libcgroups 0.7.0 a create goes on when the kernel refuses to move the container's first process into the sandbox's cgroup and `proxd` runs as root inside a user namespace; with 0.6.0 it failed. May the container then run without its limits?
- **Decision:** No. `proxd` reads the process's cgroup between libcontainer's create and start, in both modes. When it is not the sandbox's own, or cannot be read, the process is killed and the create is refused. Root inside a user namespace is not refused as such.
- **Why:** A sandbox never runs silently without its limits, and 0.6.0 failed the same create. Refusing every such host would be a new rule, and would also refuse hosts where the cgroup works.
- **Supersedes:** none
