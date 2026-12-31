| Id | Date | Decision |
|---|---|---|
| rr-operator-3650 | 2026-12-30 | Operator: while 8 closed sessions of one machine in a mesh, 64 of one mesh or 256 on the box are left, a hosted relay's coordinator leaves a new dial by relay unanswered. The words for the invariants and the mesh rule file are approved. [§](#rr-operator-3650--closed-sessions-count-until-their-connection-is-gone) |
| rr-operator-3550 | 2026-12-29 | Operator: a hosted relay's coordinator serves at most 8 sessions of one machine in a mesh, 512 of one mesh and 2,048 in all, and past one of these the oldest session ends. Its connections, its requests and its directory answers get limits of their own. [§](#rr-operator-3550--a-hosted-coordinator-bounds-its-sessions) |

### rr-operator-3650 — closed sessions count until their connection is gone

- **Date:** 2026-12-30
- **Decided by:** operator
- **Status:** in force
- **Question:** How many closed sessions, whose connection is not gone yet, may be left before new dials to a hosted relay's coordinator wait? And what do the invariants and the mesh rule file say about its sessions?
- **Decision:** 8 of one machine in a mesh, 64 of one mesh and 256 on the box. While that many are left, a new dial by relay is left unanswered before its handshake, and its dialer sends again by itself. Past the box's number, a mesh that has none left still gets in. For a direct dial only the box's number holds. The words for `docs/architecture/invariants.md` and `.claude/rules/mesh.md` are approved.
- **Why:** No reason was given. Shown as its price: a mesh of more than 64 machines that all lose their session at once waits a few seconds.
- **Supersedes:** rr-operator-3550 (in part: that a new session is always served)

### rr-operator-3550 — a hosted coordinator bounds its sessions

- **Date:** 2026-12-29
- **Decided by:** operator
- **Status:** partly superseded by rr-operator-3650
- **Question:** Which limits does the coordinator of a hosted relay set for its sessions?
- **Decision:** At most 8 sessions of one machine in a mesh, 512 of one mesh and 2,048 on the box. A new session is always served, and past one of these numbers the oldest one ends. On a connection at most 64 KiB wait in each direction. Large requests that are being read and directory answers that are being sent take room of their size: 4 MiB for a mesh and 32 MiB for the box.
- **Why:** The operator accepted the recommendation. The 8 and the 512 are the numbers that a hosted relay's connections have already. Shown as its price: a large list or directory takes more round trips on a long way, and a mesh with several large requests under way at the same moment may have some of them wait for others.
- **Supersedes:** none
