| Id | Date | Decision |
|---|---|---|
| rr-pipe-name-1 | 2026-12-23 | Operator: a Windows pipe listener keeps its last instance open until the next one stands, and the invariants say so. [§](#rr-pipe-name-1--a-windows-pipe-listener-keeps-its-name) |

### rr-pipe-name-1 — a Windows pipe listener keeps its name

- **Date:** 2026-12-23
- **Decided by:** operator
- **Status:** in force
- **Question:** When Windows cannot make the next pipe instance, proxd drops the one it has, and its client with it, and can lose the pipe's
  name to another account (`future/0262`). What should it do, and what do the invariants say?
- **Decision:** It keeps the instance it has, retries, and then serves the same client. The invariants' words for it are approved in two
  places: the host agent door's paragraph and the rule on Windows host IPC pipes.
- **Why:** The reasons shown: today the client is dropped and the name can be lost to another account.
- **Supersedes:** none
